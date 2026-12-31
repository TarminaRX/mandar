use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};

use crate::error::ProxyError;
use crate::rules::{default_intercept_rules, validate_intercept_rule, validate_rewrite_rule};
use crate::types::{
    is_binary_body, CapturedWebSocketMessage, Combinator, Condition, Direction, FlowDetail, FlowId,
    FlowMessageSnapshot, FlowQuery, FlowSummary, HttpHeader, InterceptRule, ProxyConfig,
    RewriteAction, RewriteRule, RuleActionMode, RuleId, StatusClass, WebSocketMessageDetail,
    WebSocketMessageId, WebSocketMessageKind, WebSocketMessagePage, WebSocketMessageSummary,
    WebSocketPayload, WebSocketSender,
};

const META_DEFAULT_INTERCEPTS_SEEDED: &str = "default_intercept_rules_seeded";
const BLOB_COMPRESSION_LEVEL: i32 = 3;
const WEBSOCKET_PAGE_SIZE: usize = 1000;
const WEBSOCKET_TEXT_PREVIEW_CHARACTERS: usize = 240;
const WEBSOCKET_BINARY_PREVIEW_BYTES: usize = 48;

const REQUIRED_SESSION_TABLES: [&str; 7] = [
    "flows",
    "flow_bodies",
    "flows_fts",
    "intercept_rules",
    "rewrite_rules",
    "app_config",
    "metadata",
];

const FLOW_SUMMARY_COLUMNS: &str = "flows.id, flows.started_at, flows.method, flows.scheme, \
     flows.host, flows.port, flows.path, flows.query, flows.protocol, flows.status, \
     flows.mime_type, flows.req_bytes, flows.res_bytes, flows.ttfb_ms, flows.total_ms, \
     flows.auto_modified, flows.manual_modified, flows.dropped, flows.error";

const WEBSOCKET_SUMMARY_COLUMNS: &str = "id, sender, kind, captured_at, size_bytes, preview";

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS metadata (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS flows (
    id INTEGER PRIMARY KEY,
    started_at INTEGER NOT NULL,
    method TEXT NOT NULL,
    scheme TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    path TEXT NOT NULL,
    query TEXT,
    protocol TEXT NOT NULL,
    status INTEGER,
    mime_type TEXT,
    req_bytes INTEGER NOT NULL,
    res_bytes INTEGER NOT NULL,
    ttfb_ms INTEGER,
    total_ms INTEGER,
    auto_modified INTEGER NOT NULL DEFAULT 0,
    manual_modified INTEGER NOT NULL DEFAULT 0,
    dropped INTEGER NOT NULL DEFAULT 0,
    error TEXT
);

CREATE INDEX IF NOT EXISTS idx_flows_started_at ON flows(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_flows_host ON flows(host);
CREATE INDEX IF NOT EXISTS idx_flows_method ON flows(method);
CREATE INDEX IF NOT EXISTS idx_flows_status ON flows(status);

CREATE TABLE IF NOT EXISTS flow_bodies (
    flow_id INTEGER PRIMARY KEY REFERENCES flows(id) ON DELETE CASCADE,
    req_headers_json TEXT NOT NULL,
    req_body BLOB,
    req_headers_modified_json TEXT,
    req_body_modified BLOB,
    res_headers_json TEXT,
    res_body BLOB,
    res_headers_modified_json TEXT,
    res_body_modified BLOB,
    matched_rule_ids_json TEXT NOT NULL DEFAULT '[]',
    original_start_line_json TEXT
);

CREATE VIRTUAL TABLE IF NOT EXISTS flows_fts USING fts5(
    host,
    path,
    query,
    req_text,
    res_text
);

CREATE TABLE IF NOT EXISTS websocket_messages (
    id INTEGER PRIMARY KEY,
    flow_id INTEGER NOT NULL REFERENCES flows(id) ON DELETE CASCADE,
    sender TEXT NOT NULL,
    kind TEXT NOT NULL,
    captured_at INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    preview TEXT NOT NULL,
    payload BLOB NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_websocket_messages_flow ON websocket_messages(flow_id, id);

CREATE VIRTUAL TABLE IF NOT EXISTS websocket_messages_fts USING fts5(message_text);

CREATE TRIGGER IF NOT EXISTS websocket_messages_fts_delete AFTER DELETE ON websocket_messages
BEGIN
    DELETE FROM websocket_messages_fts WHERE rowid = old.id;
END;

CREATE TABLE IF NOT EXISTS intercept_rules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL,
    sort_order INTEGER NOT NULL,
    direction TEXT NOT NULL,
    action TEXT NOT NULL,
    combinator TEXT NOT NULL,
    conditions_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS rewrite_rules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL,
    sort_order INTEGER NOT NULL,
    direction TEXT NOT NULL,
    stop_on_match INTEGER NOT NULL,
    combinator TEXT NOT NULL,
    conditions_json TEXT NOT NULL,
    actions_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    config_json TEXT NOT NULL
);
"#;

/// Includes the start time because an imported session can reuse the id of an open WebSocket.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WebSocketFlowKey {
    flow_id: FlowId,
    started_at_ms: i64,
}

impl From<&FlowSummary> for WebSocketFlowKey {
    fn from(flow: &FlowSummary) -> Self {
        Self {
            flow_id: flow.id,
            started_at_ms: flow.started_at_ms,
        }
    }
}

#[derive(Clone)]
pub struct Storage {
    connection: Arc<Mutex<Connection>>,
}

impl Storage {
    pub fn open_in_memory() -> Result<Self, ProxyError> {
        let connection = Connection::open_in_memory()?;
        let storage = Self {
            connection: Arc::new(Mutex::new(connection)),
        };
        storage.initialize_database()?;
        Ok(storage)
    }

    pub fn open_file(path: &Path) -> Result<Self, ProxyError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let connection = Connection::open(path)?;
        let storage = Self {
            connection: Arc::new(Mutex::new(connection)),
        };
        storage.initialize_database()?;
        Ok(storage)
    }

    fn lock_connection(&self) -> Result<MutexGuard<'_, Connection>, ProxyError> {
        self.connection
            .lock()
            .map_err(|_| ProxyError::Storage("database connection mutex is poisoned".to_owned()))
    }

    fn initialize_database(&self) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.execute_batch(SCHEMA_SQL)?;
        add_original_start_line_column(&connection)?;

        let seeded: Option<String> = connection
            .query_row(
                "SELECT value FROM metadata WHERE key = ?1",
                params![META_DEFAULT_INTERCEPTS_SEEDED],
                |row| row.get(0),
            )
            .optional()?;
        if seeded.is_some() {
            return Ok(());
        }

        let transaction = connection.transaction()?;
        let existing_rule_count: i64 =
            transaction.query_row("SELECT COUNT(*) FROM intercept_rules", [], |row| row.get(0))?;
        if existing_rule_count == 0 {
            for rule in default_intercept_rules() {
                upsert_intercept_rule_on_connection(&transaction, &rule)?;
            }
        }
        transaction.execute(
            "INSERT INTO metadata (key, value) VALUES (?1, '1') \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![META_DEFAULT_INTERCEPTS_SEEDED],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn insert_flow(&self, flow: &FlowDetail) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        insert_flow_on_connection(&transaction, flow)?;
        transaction.commit()?;
        Ok(())
    }

    pub(crate) fn insert_flow_if_id_is_free(&self, flow: &FlowDetail) -> Result<bool, ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        let id_is_taken: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM flows WHERE id = ?1)",
            params![flow_id_to_sql(flow.summary.id)?],
            |row| row.get(0),
        )?;
        if id_is_taken {
            return Ok(false);
        }

        insert_flow_on_connection(&transaction, flow)?;
        transaction.commit()?;
        Ok(true)
    }

    /// Returns false when the flow was deleted, even if an imported one has taken its id since.
    pub(crate) fn update_flow_if_present(&self, flow: &FlowDetail) -> Result<bool, ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        let is_present: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM flows WHERE id = ?1 AND started_at = ?2)",
            params![flow_id_to_sql(flow.summary.id)?, flow.summary.started_at_ms],
            |row| row.get(0),
        )?;
        if !is_present {
            return Ok(false);
        }

        update_flow_on_connection(&transaction, flow)?;
        transaction.commit()?;
        Ok(true)
    }

    pub fn update_flow_response(&self, flow: &FlowDetail) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        update_flow_on_connection(&transaction, flow)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn query_flows(&self, query: &FlowQuery) -> Result<Vec<FlowSummary>, ProxyError> {
        let mut conditions: Vec<String> = Vec::new();
        let mut parameters: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(search) = query
            .search
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let fts_query = build_fts_query(search);
            if fts_query.is_empty() {
                conditions.push("1 = 0".to_owned());
            } else {
                conditions.push(
                    "(flows.id IN (SELECT rowid FROM flows_fts WHERE flows_fts MATCH ?) \
                     OR flows.id IN (SELECT flow_id FROM websocket_messages WHERE id IN \
                     (SELECT rowid FROM websocket_messages_fts \
                     WHERE websocket_messages_fts MATCH ?)))"
                        .to_owned(),
                );
                parameters.push(Box::new(fts_query.clone()));
                parameters.push(Box::new(fts_query));
            }
        }

        if let Some(host) = query
            .host
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            conditions.push("LOWER(flows.host) LIKE LOWER(?) ESCAPE '\\'".to_owned());
            parameters.push(Box::new(format!("%{}%", escape_like_pattern(host))));
        }

        if let Some(method) = query
            .method
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            conditions.push("UPPER(flows.method) = UPPER(?)".to_owned());
            parameters.push(Box::new(method.to_owned()));
        }

        if let Some(status_class) = query.status_class {
            let (minimum_status, maximum_status): (i64, i64) = match status_class {
                StatusClass::TwoXx => (200, 299),
                StatusClass::ThreeXx => (300, 399),
                StatusClass::FourXx => (400, 499),
                StatusClass::FiveXx => (500, 599),
            };
            conditions.push("flows.status >= ? AND flows.status <= ?".to_owned());
            parameters.push(Box::new(minimum_status));
            parameters.push(Box::new(maximum_status));
        }

        if query.modified_only {
            conditions.push("(flows.auto_modified != 0 OR flows.manual_modified != 0)".to_owned());
        }

        if let Some(before_id) = query.before_id {
            conditions.push("flows.id < ?".to_owned());
            parameters.push(Box::new(flow_id_to_sql(before_id)?));
        }

        let mut sql = format!("SELECT {FLOW_SUMMARY_COLUMNS} FROM flows");
        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY flows.id DESC LIMIT ?");

        let limit = sql_from_usize(query.limit, "limit")?;
        parameters.push(Box::new(limit));

        let connection = self.lock_connection()?;
        let mut statement = connection.prepare(&sql)?;
        let parameter_refs: Vec<&dyn rusqlite::ToSql> = parameters
            .iter()
            .map(|parameter| parameter.as_ref())
            .collect();
        let mut rows = statement.query(params_from_iter(parameter_refs))?;

        let mut summaries = Vec::new();
        while let Some(row) = rows.next()? {
            summaries.push(flow_summary_from_row(row)?);
        }
        Ok(summaries)
    }

    pub fn get_flow_detail(&self, flow_id: FlowId) -> Result<Option<FlowDetail>, ProxyError> {
        let connection = self.lock_connection()?;
        let flow_id_sql = flow_id_to_sql(flow_id)?;

        let flow_sql = format!("SELECT {FLOW_SUMMARY_COLUMNS} FROM flows WHERE id = ?1");
        let mut flow_statement = connection.prepare(&flow_sql)?;
        let mut flow_rows = flow_statement.query(params![flow_id_sql])?;
        let summary = match flow_rows.next()? {
            Some(row) => flow_summary_from_row(row)?,
            None => return Ok(None),
        };

        let mut body_statement = connection.prepare(
            "SELECT req_headers_json, req_body, req_headers_modified_json, req_body_modified, \
             res_headers_json, res_body, res_headers_modified_json, res_body_modified, \
             matched_rule_ids_json, original_start_line_json FROM flow_bodies WHERE flow_id = ?1",
        )?;
        let mut body_rows = body_statement.query(params![flow_id_sql])?;
        let Some(row) = body_rows.next()? else {
            return Err(ProxyError::Storage(format!(
                "missing body row for flow {flow_id}"
            )));
        };

        let req_headers_json: String = row.get(0)?;
        let req_body: Option<Vec<u8>> = row.get(1)?;
        let req_headers_modified_json: Option<String> = row.get(2)?;
        let req_body_modified: Option<Vec<u8>> = row.get(3)?;
        let res_headers_json: Option<String> = row.get(4)?;
        let res_body: Option<Vec<u8>> = row.get(5)?;
        let res_headers_modified_json: Option<String> = row.get(6)?;
        let res_body_modified: Option<Vec<u8>> = row.get(7)?;
        let matched_rule_ids_json: String = row.get(8)?;
        let original_start_line_json: Option<String> = row.get(9)?;

        let request_original =
            read_snapshot(Some(req_headers_json), req_body)?.ok_or_else(|| {
                ProxyError::Storage(format!(
                    "flow {flow_id} is missing original request headers"
                ))
            })?;
        let request_modified = read_snapshot(req_headers_modified_json, req_body_modified)?;
        let response_original = read_snapshot(res_headers_json, res_body)?;
        let response_modified = read_snapshot(res_headers_modified_json, res_body_modified)?;

        let matched_rule_ids: Vec<RuleId> =
            serde_json::from_str(&matched_rule_ids_json).map_err(|error| {
                ProxyError::Storage(format!("invalid stored matched rule ids JSON: {error}"))
            })?;

        let original_start_line = match original_start_line_json {
            Some(json) => Some(serde_json::from_str(&json).map_err(|error| {
                ProxyError::Storage(format!("invalid stored start line JSON: {error}"))
            })?),
            None => None,
        };

        Ok(Some(FlowDetail {
            summary,
            original_start_line,
            request_original,
            request_modified,
            response_original,
            response_modified,
            matched_rule_ids,
        }))
    }

    /// Returns `None` when the flow no longer exists, for example after History was cleared.
    pub(crate) fn append_websocket_messages(
        &self,
        flow_key: WebSocketFlowKey,
        messages: &[CapturedWebSocketMessage],
    ) -> Result<Option<FlowSummary>, ProxyError> {
        let mut client_bytes = 0;
        let mut server_bytes = 0;
        for message in messages {
            match message.sender {
                WebSocketSender::Client => client_bytes += message.size_bytes,
                WebSocketSender::Server => server_bytes += message.size_bytes,
            }
        }

        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        let updated_flow = update_websocket_flow_on_connection(
            &transaction,
            flow_key,
            "req_bytes = req_bytes + ?3, res_bytes = res_bytes + ?4",
            &[
                &sql_from_usize(client_bytes, "request_bytes")?,
                &sql_from_usize(server_bytes, "response_bytes")?,
            ],
        )?;
        if updated_flow.is_none() {
            return Ok(None);
        }

        for message in messages {
            insert_websocket_message_on_connection(&transaction, flow_key.flow_id, message)?;
        }
        transaction.commit()?;
        Ok(updated_flow)
    }

    pub(crate) fn set_websocket_flow_error(
        &self,
        flow_key: WebSocketFlowKey,
        reason: &str,
    ) -> Result<Option<FlowSummary>, ProxyError> {
        let connection = self.lock_connection()?;
        update_websocket_flow_on_connection(&connection, flow_key, "error = ?3", &[&reason])
    }

    pub(crate) fn finish_websocket_flow(
        &self,
        flow_key: WebSocketFlowKey,
        total_ms: u64,
    ) -> Result<Option<FlowSummary>, ProxyError> {
        let total_ms = optional_u64_to_sql(Some(total_ms), "total_ms")?;
        let connection = self.lock_connection()?;
        update_websocket_flow_on_connection(&connection, flow_key, "total_ms = ?3", &[&total_ms])
    }

    pub fn list_websocket_messages(
        &self,
        flow_id: FlowId,
        after: Option<WebSocketMessageId>,
    ) -> Result<WebSocketMessagePage, ProxyError> {
        let after_id = match after {
            Some(message_id) => websocket_message_id_to_sql(message_id)?,
            None => 0,
        };
        let page_size = sql_from_usize(WEBSOCKET_PAGE_SIZE, "page size")?;

        let connection = self.lock_connection()?;
        let sql = format!(
            "SELECT {WEBSOCKET_SUMMARY_COLUMNS} FROM websocket_messages \
             WHERE flow_id = ?1 AND id > ?2 ORDER BY id ASC LIMIT ?3"
        );
        let mut statement = connection.prepare(&sql)?;
        let mut rows = statement.query(params![flow_id_to_sql(flow_id)?, after_id, page_size])?;

        let mut messages = Vec::new();
        while let Some(row) = rows.next()? {
            messages.push(websocket_message_summary_from_row(row)?);
        }
        let has_more = messages.len() == WEBSOCKET_PAGE_SIZE;
        Ok(WebSocketMessagePage { messages, has_more })
    }

    pub fn get_websocket_message(
        &self,
        message_id: WebSocketMessageId,
    ) -> Result<Option<WebSocketMessageDetail>, ProxyError> {
        let connection = self.lock_connection()?;
        let sql = format!(
            "SELECT {WEBSOCKET_SUMMARY_COLUMNS}, payload FROM websocket_messages WHERE id = ?1"
        );
        let mut statement = connection.prepare(&sql)?;
        let mut rows = statement.query(params![websocket_message_id_to_sql(message_id)?])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };

        let summary = websocket_message_summary_from_row(row)?;
        let compressed_payload: Vec<u8> = row.get(6)?;
        let payload_bytes = decompress_body_blob(&compressed_payload)?;
        let payload = match readable_websocket_text(summary.kind, &payload_bytes) {
            Some(text) => WebSocketPayload::Text {
                text: text.into_owned(),
            },
            None => WebSocketPayload::Binary {
                base64: BASE64_STANDARD.encode(&payload_bytes),
            },
        };
        Ok(Some(WebSocketMessageDetail {
            is_truncated: payload_bytes.len() < summary.size_bytes,
            summary,
            payload,
        }))
    }

    pub fn delete_flow(&self, flow_id: FlowId) -> Result<bool, ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        let flow_id_sql = flow_id_to_sql(flow_id)?;

        transaction.execute(
            "DELETE FROM flows_fts WHERE rowid = ?1",
            params![flow_id_sql],
        )?;
        let deleted_rows =
            transaction.execute("DELETE FROM flows WHERE id = ?1", params![flow_id_sql])?;
        transaction.commit()?;
        Ok(deleted_rows > 0)
    }

    pub fn clear_history(&self) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        delete_all_flows_on_connection(&transaction)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn count_flows(&self) -> Result<u64, ProxyError> {
        let connection = self.lock_connection()?;
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM flows", [], |row| row.get(0))?;
        u64_from_sql(count, "flow_count")
    }

    pub fn max_flow_id(&self) -> Result<u64, ProxyError> {
        let connection = self.lock_connection()?;
        let maximum_flow_id: Option<i64> =
            connection.query_row("SELECT MAX(id) FROM flows", [], |row| row.get(0))?;

        match maximum_flow_id {
            Some(value) => u64_from_sql(value, "max_flow_id"),
            None => Ok(0),
        }
    }

    pub fn export_session(&self, dest: &Path) -> Result<(), ProxyError> {
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        if dest.exists() {
            std::fs::remove_file(dest)?;
        }

        let dest_str = dest
            .to_str()
            .ok_or_else(|| ProxyError::Validation("export path is not valid UTF-8".to_owned()))?;
        let connection = self.lock_connection()?;
        connection.execute("VACUUM INTO ?1", params![dest_str])?;
        Ok(())
    }

    pub fn import_session(&self, src: &Path) -> Result<(), ProxyError> {
        if !src.exists() {
            return Err(ProxyError::Validation(format!(
                "session file does not exist: {}",
                src.display()
            )));
        }

        let src_str = src
            .to_str()
            .ok_or_else(|| ProxyError::Validation("import path is not valid UTF-8".to_owned()))?;
        let mut connection = self.lock_connection()?;
        connection.execute("ATTACH DATABASE ?1 AS imported", params![src_str])?;

        let import_result = copy_attached_session(&mut connection);
        let detach_result = connection
            .execute_batch("DETACH DATABASE imported")
            .map_err(ProxyError::from);
        detach_result?;
        import_result
    }

    pub fn list_intercept_rules(&self) -> Result<Vec<InterceptRule>, ProxyError> {
        let connection = self.lock_connection()?;
        let mut statement = connection.prepare(
            "SELECT id, name, enabled, sort_order, direction, action, combinator, conditions_json \
             FROM intercept_rules ORDER BY sort_order ASC, id ASC",
        )?;
        let mut rows = statement.query([])?;
        let mut rules = Vec::new();

        while let Some(row) = rows.next()? {
            rules.push(intercept_rule_from_row(row)?);
        }

        Ok(rules)
    }

    pub fn save_intercept_rule(&self, rule: &InterceptRule) -> Result<(), ProxyError> {
        validate_intercept_rule(rule)?;
        let connection = self.lock_connection()?;
        upsert_intercept_rule_on_connection(&connection, rule)?;
        Ok(())
    }

    pub fn delete_intercept_rule(&self, rule_id: &RuleId) -> Result<bool, ProxyError> {
        let connection = self.lock_connection()?;
        let deleted = connection.execute(
            "DELETE FROM intercept_rules WHERE id = ?1",
            params![rule_id.0],
        )?;
        Ok(deleted > 0)
    }

    pub fn reorder_intercept_rules(&self, ordered_ids: &[RuleId]) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        reorder_rules_table(&transaction, "intercept_rules", ordered_ids)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn list_rewrite_rules(&self) -> Result<Vec<RewriteRule>, ProxyError> {
        let connection = self.lock_connection()?;
        let mut statement = connection.prepare(
            "SELECT id, name, enabled, sort_order, direction, stop_on_match, combinator, \
             conditions_json, actions_json FROM rewrite_rules ORDER BY sort_order ASC, id ASC",
        )?;
        let mut rows = statement.query([])?;
        let mut rules = Vec::new();

        while let Some(row) = rows.next()? {
            rules.push(rewrite_rule_from_row(row)?);
        }

        Ok(rules)
    }

    pub fn save_rewrite_rule(&self, rule: &RewriteRule) -> Result<(), ProxyError> {
        validate_rewrite_rule(rule)?;
        let connection = self.lock_connection()?;
        upsert_rewrite_rule_on_connection(&connection, rule)?;
        Ok(())
    }

    pub fn delete_rewrite_rule(&self, rule_id: &RuleId) -> Result<bool, ProxyError> {
        let connection = self.lock_connection()?;
        let deleted = connection.execute(
            "DELETE FROM rewrite_rules WHERE id = ?1",
            params![rule_id.0],
        )?;
        Ok(deleted > 0)
    }

    pub fn reorder_rewrite_rules(&self, ordered_ids: &[RuleId]) -> Result<(), ProxyError> {
        let mut connection = self.lock_connection()?;
        let transaction = connection.transaction()?;
        reorder_rules_table(&transaction, "rewrite_rules", ordered_ids)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn load_config(&self) -> Result<ProxyConfig, ProxyError> {
        let connection = self.lock_connection()?;
        let raw: Option<String> = connection
            .query_row(
                "SELECT config_json FROM app_config WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json) => {
                let config: ProxyConfig = serde_json::from_str(&json).map_err(|error| {
                    ProxyError::Storage(format!("invalid stored proxy config: {error}"))
                })?;
                Ok(config)
            }
            None => Ok(ProxyConfig::default()),
        }
    }

    pub fn save_config(&self, config: &ProxyConfig) -> Result<(), ProxyError> {
        config.validate()?;
        let json = serde_json::to_string(config).map_err(|error| {
            ProxyError::Storage(format!("failed to serialize proxy config: {error}"))
        })?;
        let connection = self.lock_connection()?;
        connection.execute(
            "INSERT INTO app_config (id, config_json) VALUES (1, ?1) \
             ON CONFLICT(id) DO UPDATE SET config_json = excluded.config_json",
            params![json],
        )?;
        Ok(())
    }
}

struct FlowSummarySqlValues {
    id: i64,
    started_at: i64,
    method: String,
    scheme: String,
    host: String,
    port: i64,
    path: String,
    query: Option<String>,
    protocol: String,
    status: Option<i64>,
    mime_type: Option<String>,
    req_bytes: i64,
    res_bytes: i64,
    ttfb_ms: Option<i64>,
    total_ms: Option<i64>,
    auto_modified: i64,
    manual_modified: i64,
    dropped: i64,
    error: Option<String>,
}

fn flow_summary_to_sql_values(summary: &FlowSummary) -> Result<FlowSummarySqlValues, ProxyError> {
    let status = summary.status.map(i64::from);
    let ttfb_ms = optional_u64_to_sql(summary.ttfb_ms, "ttfb_ms")?;
    let total_ms = optional_u64_to_sql(summary.total_ms, "total_ms")?;

    Ok(FlowSummarySqlValues {
        id: flow_id_to_sql(summary.id)?,
        started_at: summary.started_at_ms,
        method: summary.method.clone(),
        scheme: summary.scheme.clone(),
        host: summary.host.clone(),
        port: i64::from(summary.port),
        path: summary.path.clone(),
        query: summary.query.clone(),
        protocol: summary.protocol.clone(),
        status,
        mime_type: summary.mime_type.clone(),
        req_bytes: sql_from_usize(summary.request_bytes, "request_bytes")?,
        res_bytes: sql_from_usize(summary.response_bytes, "response_bytes")?,
        ttfb_ms,
        total_ms,
        auto_modified: bool_to_sql(summary.auto_modified),
        manual_modified: bool_to_sql(summary.manual_modified),
        dropped: bool_to_sql(summary.dropped),
        error: summary.error.clone(),
    })
}

fn insert_flow_on_connection(connection: &Connection, flow: &FlowDetail) -> Result<(), ProxyError> {
    let values = flow_summary_to_sql_values(&flow.summary)?;
    connection.execute(
        "INSERT INTO flows (id, started_at, method, scheme, host, port, path, query, protocol, \
         status, mime_type, req_bytes, res_bytes, ttfb_ms, total_ms, auto_modified, \
         manual_modified, dropped, error) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, \
         ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            values.id,
            values.started_at,
            values.method,
            values.scheme,
            values.host,
            values.port,
            values.path,
            values.query,
            values.protocol,
            values.status,
            values.mime_type,
            values.req_bytes,
            values.res_bytes,
            values.ttfb_ms,
            values.total_ms,
            values.auto_modified,
            values.manual_modified,
            values.dropped,
            values.error,
        ],
    )?;

    let bodies = encode_flow_bodies(flow)?;
    connection.execute(
        "INSERT INTO flow_bodies (flow_id, req_headers_json, req_body, \
         req_headers_modified_json, req_body_modified, res_headers_json, res_body, \
         res_headers_modified_json, res_body_modified, matched_rule_ids_json, \
         original_start_line_json) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            values.id,
            bodies.req_headers_json,
            bodies.req_body,
            bodies.req_headers_modified_json,
            bodies.req_body_modified,
            bodies.res_headers_json,
            bodies.res_body,
            bodies.res_headers_modified_json,
            bodies.res_body_modified,
            bodies.matched_rule_ids_json,
            bodies.original_start_line_json,
        ],
    )?;

    refresh_flow_fts(
        connection,
        &flow.summary,
        &flow.request_original,
        flow.request_modified.as_ref(),
        flow.response_original.as_ref(),
        flow.response_modified.as_ref(),
    )?;
    Ok(())
}

fn update_flow_on_connection(connection: &Connection, flow: &FlowDetail) -> Result<(), ProxyError> {
    let summary = &flow.summary;

    let updated_summary_rows = update_flow_summary_on_connection(connection, summary)?;
    if updated_summary_rows == 0 {
        return Err(ProxyError::Storage(format!(
            "flow {} does not exist",
            summary.id
        )));
    }

    let updated_body_rows = update_flow_bodies_on_connection(connection, flow)?;
    if updated_body_rows == 0 {
        return Err(ProxyError::Storage(format!(
            "flow bodies for {} do not exist",
            summary.id
        )));
    }

    refresh_flow_fts(
        connection,
        summary,
        &flow.request_original,
        flow.request_modified.as_ref(),
        flow.response_original.as_ref(),
        flow.response_modified.as_ref(),
    )
}

fn update_flow_summary_on_connection(
    connection: &Connection,
    summary: &FlowSummary,
) -> Result<usize, ProxyError> {
    let values = flow_summary_to_sql_values(summary)?;
    let updated_rows = connection.execute(
        "UPDATE flows SET started_at = ?1, method = ?2, scheme = ?3, host = ?4, port = ?5, \
         path = ?6, query = ?7, protocol = ?8, status = ?9, mime_type = ?10, req_bytes = ?11, \
         res_bytes = ?12, ttfb_ms = ?13, total_ms = ?14, auto_modified = ?15, \
         manual_modified = ?16, dropped = ?17, error = ?18 WHERE id = ?19",
        params![
            values.started_at,
            values.method,
            values.scheme,
            values.host,
            values.port,
            values.path,
            values.query,
            values.protocol,
            values.status,
            values.mime_type,
            values.req_bytes,
            values.res_bytes,
            values.ttfb_ms,
            values.total_ms,
            values.auto_modified,
            values.manual_modified,
            values.dropped,
            values.error,
            values.id,
        ],
    )?;
    Ok(updated_rows)
}

fn update_flow_bodies_on_connection(
    connection: &Connection,
    flow: &FlowDetail,
) -> Result<usize, ProxyError> {
    let flow_id_sql = flow_id_to_sql(flow.summary.id)?;
    let bodies = encode_flow_bodies(flow)?;
    let updated_rows = connection.execute(
        "UPDATE flow_bodies SET req_headers_json = ?1, req_body = ?2, \
         req_headers_modified_json = ?3, req_body_modified = ?4, res_headers_json = ?5, \
         res_body = ?6, res_headers_modified_json = ?7, res_body_modified = ?8, \
         matched_rule_ids_json = ?9, original_start_line_json = ?10 WHERE flow_id = ?11",
        params![
            bodies.req_headers_json,
            bodies.req_body,
            bodies.req_headers_modified_json,
            bodies.req_body_modified,
            bodies.res_headers_json,
            bodies.res_body,
            bodies.res_headers_modified_json,
            bodies.res_body_modified,
            bodies.matched_rule_ids_json,
            bodies.original_start_line_json,
            flow_id_sql,
        ],
    )?;
    Ok(updated_rows)
}

struct EncodedFlowBodies {
    req_headers_json: String,
    req_body: Vec<u8>,
    req_headers_modified_json: Option<String>,
    req_body_modified: Option<Vec<u8>>,
    res_headers_json: Option<String>,
    res_body: Option<Vec<u8>>,
    res_headers_modified_json: Option<String>,
    res_body_modified: Option<Vec<u8>>,
    matched_rule_ids_json: String,
    original_start_line_json: Option<String>,
}

fn encode_flow_bodies(flow: &FlowDetail) -> Result<EncodedFlowBodies, ProxyError> {
    let (req_headers_json, req_body) = encode_snapshot_for_storage(&flow.request_original)?;

    let (req_headers_modified_json, req_body_modified) = match &flow.request_modified {
        Some(snapshot) => {
            let (headers_json, body) = encode_snapshot_for_storage(snapshot)?;
            (Some(headers_json), Some(body))
        }
        None => (None, None),
    };

    let (res_headers_json, res_body) = match &flow.response_original {
        Some(snapshot) => {
            let (headers_json, body) = encode_snapshot_for_storage(snapshot)?;
            (Some(headers_json), Some(body))
        }
        None => (None, None),
    };

    let (res_headers_modified_json, res_body_modified) = match &flow.response_modified {
        Some(snapshot) => {
            let (headers_json, body) = encode_snapshot_for_storage(snapshot)?;
            (Some(headers_json), Some(body))
        }
        None => (None, None),
    };

    let matched_rule_ids_json = serde_json::to_string(&flow.matched_rule_ids).map_err(|error| {
        ProxyError::Storage(format!("failed to serialize matched rule ids: {error}"))
    })?;

    let original_start_line_json = match &flow.original_start_line {
        Some(start_line) => Some(serde_json::to_string(start_line).map_err(|error| {
            ProxyError::Storage(format!("failed to serialize start line: {error}"))
        })?),
        None => None,
    };

    Ok(EncodedFlowBodies {
        req_headers_json,
        req_body,
        req_headers_modified_json,
        req_body_modified,
        res_headers_json,
        res_body,
        res_headers_modified_json,
        res_body_modified,
        matched_rule_ids_json,
        original_start_line_json,
    })
}

fn encode_snapshot_for_storage(
    snapshot: &FlowMessageSnapshot,
) -> Result<(String, Vec<u8>), ProxyError> {
    let headers_json = serde_json::to_string(&snapshot.headers)
        .map_err(|error| ProxyError::Storage(format!("failed to serialize headers: {error}")))?;
    let raw_body = snapshot.body_bytes()?;
    let compressed_body = compress_body_blob(&raw_body)?;
    Ok((headers_json, compressed_body))
}

fn read_snapshot(
    headers_json: Option<String>,
    body_blob: Option<Vec<u8>>,
) -> Result<Option<FlowMessageSnapshot>, ProxyError> {
    let Some(headers_json) = headers_json else {
        return Ok(None);
    };
    let headers: Vec<HttpHeader> = serde_json::from_str(&headers_json)
        .map_err(|error| ProxyError::Storage(format!("invalid stored headers JSON: {error}")))?;
    let raw_body = match body_blob {
        Some(blob) => decompress_body_blob(&blob)?,
        None => Vec::new(),
    };
    Ok(Some(FlowMessageSnapshot::from_parts(headers, &raw_body)))
}

fn compress_body_blob(raw_body: &[u8]) -> Result<Vec<u8>, ProxyError> {
    if raw_body.is_empty() {
        return Ok(Vec::new());
    }

    zstd::stream::encode_all(raw_body, BLOB_COMPRESSION_LEVEL)
        .map_err(|error| ProxyError::Codec(format!("failed to compress body blob: {error}")))
}

fn decompress_body_blob(blob: &[u8]) -> Result<Vec<u8>, ProxyError> {
    if blob.is_empty() {
        return Ok(Vec::new());
    }

    zstd::stream::decode_all(blob)
        .map_err(|error| ProxyError::Codec(format!("failed to decompress body blob: {error}")))
}

fn refresh_flow_fts(
    connection: &Connection,
    summary: &FlowSummary,
    request_original: &FlowMessageSnapshot,
    request_modified: Option<&FlowMessageSnapshot>,
    response_original: Option<&FlowMessageSnapshot>,
    response_modified: Option<&FlowMessageSnapshot>,
) -> Result<(), ProxyError> {
    let row_id = flow_id_to_sql(summary.id)?;
    connection.execute("DELETE FROM flows_fts WHERE rowid = ?1", params![row_id])?;

    let request_text = searchable_body_text(Some(request_original), request_modified);
    let response_text = searchable_body_text(response_original, response_modified);

    connection.execute(
        "INSERT INTO flows_fts (rowid, host, path, query, req_text, res_text) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            row_id,
            summary.host,
            summary.path,
            summary.query,
            request_text,
            response_text,
        ],
    )?;
    Ok(())
}

fn searchable_body_text(
    original: Option<&FlowMessageSnapshot>,
    modified: Option<&FlowMessageSnapshot>,
) -> String {
    let original_text = original.and_then(|snapshot| snapshot.body_text.as_deref());
    let modified_text = modified.and_then(|snapshot| snapshot.body_text.as_deref());

    match (original_text, modified_text) {
        (Some(original_value), Some(modified_value)) if original_value != modified_value => {
            format!("{original_value}\n{modified_value}")
        }
        (Some(original_value), _) => original_value.to_owned(),
        (None, Some(modified_value)) => modified_value.to_owned(),
        (None, None) => String::new(),
    }
}

fn update_websocket_flow_on_connection(
    connection: &Connection,
    flow_key: WebSocketFlowKey,
    assignments: &str,
    assigned_values: &[&dyn rusqlite::ToSql],
) -> Result<Option<FlowSummary>, ProxyError> {
    let flow_id = flow_id_to_sql(flow_key.flow_id)?;
    let mut parameters: Vec<&dyn rusqlite::ToSql> = vec![&flow_id, &flow_key.started_at_ms];
    parameters.extend_from_slice(assigned_values);

    let sql = format!(
        "UPDATE flows SET {assignments} WHERE id = ?1 AND started_at = ?2 \
         RETURNING {FLOW_SUMMARY_COLUMNS}"
    );
    let mut statement = connection.prepare(&sql)?;
    let mut rows = statement.query(params_from_iter(parameters))?;
    match rows.next()? {
        Some(row) => Ok(Some(flow_summary_from_row(row)?)),
        None => Ok(None),
    }
}

fn insert_websocket_message_on_connection(
    connection: &Connection,
    flow_id: FlowId,
    message: &CapturedWebSocketMessage,
) -> Result<(), ProxyError> {
    let readable_text = readable_websocket_text(message.kind, &message.payload);
    let preview = match &readable_text {
        Some(text) => text
            .chars()
            .take(WEBSOCKET_TEXT_PREVIEW_CHARACTERS)
            .collect(),
        None => binary_preview(&message.payload),
    };

    connection.execute(
        "INSERT INTO websocket_messages (flow_id, sender, kind, captured_at, size_bytes, \
         preview, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            flow_id_to_sql(flow_id)?,
            websocket_sender_to_db(message.sender),
            websocket_message_kind_to_db(message.kind),
            message.captured_at_ms,
            sql_from_usize(message.size_bytes, "size_bytes")?,
            preview,
            compress_body_blob(&message.payload)?,
        ],
    )?;

    if let Some(text) = readable_text {
        connection.execute(
            "INSERT INTO websocket_messages_fts (rowid, message_text) VALUES (?1, ?2)",
            params![connection.last_insert_rowid(), text],
        )?;
    }
    Ok(())
}

/// Many servers send JSON in binary frames, so readable bytes count as text too.
fn readable_websocket_text(kind: WebSocketMessageKind, payload: &[u8]) -> Option<Cow<'_, str>> {
    match kind {
        WebSocketMessageKind::Text | WebSocketMessageKind::Close => {
            Some(String::from_utf8_lossy(payload))
        }
        WebSocketMessageKind::Binary if is_binary_body(payload) => None,
        WebSocketMessageKind::Binary => Some(String::from_utf8_lossy(payload)),
    }
}

fn binary_preview(payload: &[u8]) -> String {
    let previewed_bytes = &payload[..payload.len().min(WEBSOCKET_BINARY_PREVIEW_BYTES)];
    let hex_bytes: Vec<String> = previewed_bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    hex_bytes.join(" ")
}

fn websocket_message_summary_from_row(
    row: &Row<'_>,
) -> Result<WebSocketMessageSummary, ProxyError> {
    let raw_id: i64 = row.get(0)?;
    let sender_raw: String = row.get(1)?;
    let kind_raw: String = row.get(2)?;
    let size_bytes_raw: i64 = row.get(4)?;

    Ok(WebSocketMessageSummary {
        id: WebSocketMessageId(u64_from_sql(raw_id, "id")?),
        sender: websocket_sender_from_db(&sender_raw)?,
        kind: websocket_message_kind_from_db(&kind_raw)?,
        captured_at_ms: row.get(3)?,
        size_bytes: usize_from_sql(size_bytes_raw, "size_bytes")?,
        preview: row.get(5)?,
    })
}

fn flow_summary_from_row(row: &Row<'_>) -> Result<FlowSummary, ProxyError> {
    let raw_id: i64 = row.get(0)?;
    let port_raw: i64 = row.get(5)?;
    let status_raw: Option<i64> = row.get(9)?;
    let req_bytes_raw: i64 = row.get(11)?;
    let res_bytes_raw: i64 = row.get(12)?;
    let ttfb_raw: Option<i64> = row.get(13)?;
    let total_raw: Option<i64> = row.get(14)?;
    let auto_modified_raw: i64 = row.get(15)?;
    let manual_modified_raw: i64 = row.get(16)?;
    let dropped_raw: i64 = row.get(17)?;

    Ok(FlowSummary {
        id: flow_id_from_sql(raw_id)?,
        started_at_ms: row.get(1)?,
        method: row.get(2)?,
        scheme: row.get(3)?,
        host: row.get(4)?,
        port: u16_from_sql(port_raw, "port")?,
        path: row.get(6)?,
        query: row.get(7)?,
        protocol: row.get(8)?,
        status: optional_u16_from_sql(status_raw, "status")?,
        mime_type: row.get(10)?,
        request_bytes: usize_from_sql(req_bytes_raw, "req_bytes")?,
        response_bytes: usize_from_sql(res_bytes_raw, "res_bytes")?,
        ttfb_ms: optional_u64_from_sql(ttfb_raw, "ttfb_ms")?,
        total_ms: optional_u64_from_sql(total_raw, "total_ms")?,
        auto_modified: auto_modified_raw != 0,
        manual_modified: manual_modified_raw != 0,
        dropped: dropped_raw != 0,
        error: row.get(18)?,
    })
}

fn build_fts_query(search: &str) -> String {
    let mut terms = Vec::new();
    for token in search.split_whitespace() {
        if !token.chars().any(char::is_alphanumeric) {
            continue;
        }
        let escaped = token.replace('"', "\"\"");
        terms.push(format!("\"{escaped}\"*"));
    }
    terms.join(" ")
}

fn escape_like_pattern(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for character in input.chars() {
        if matches!(character, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn upsert_intercept_rule_on_connection(
    connection: &Connection,
    rule: &InterceptRule,
) -> Result<(), ProxyError> {
    let conditions_json = serde_json::to_string(&rule.conditions)
        .map_err(|error| ProxyError::Storage(format!("failed to serialize conditions: {error}")))?;
    connection.execute(
        "INSERT INTO intercept_rules (id, name, enabled, sort_order, direction, action, \
         combinator, conditions_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, enabled = excluded.enabled, \
         sort_order = excluded.sort_order, direction = excluded.direction, \
         action = excluded.action, combinator = excluded.combinator, \
         conditions_json = excluded.conditions_json",
        params![
            rule.id.0,
            rule.name,
            bool_to_sql(rule.enabled),
            rule.sort_order,
            direction_to_db(rule.direction),
            rule_action_to_db(rule.action),
            combinator_to_db(rule.combinator),
            conditions_json,
        ],
    )?;
    Ok(())
}

fn intercept_rule_from_row(row: &Row<'_>) -> Result<InterceptRule, ProxyError> {
    let enabled_raw: i64 = row.get(2)?;
    let direction_raw: String = row.get(4)?;
    let action_raw: String = row.get(5)?;
    let combinator_raw: String = row.get(6)?;
    let conditions_json: String = row.get(7)?;
    let conditions: Vec<Condition> = serde_json::from_str(&conditions_json)
        .map_err(|error| ProxyError::Storage(format!("invalid stored conditions JSON: {error}")))?;

    Ok(InterceptRule {
        id: RuleId(row.get(0)?),
        name: row.get(1)?,
        enabled: enabled_raw != 0,
        sort_order: row.get(3)?,
        direction: direction_from_db(&direction_raw)?,
        action: rule_action_from_db(&action_raw)?,
        combinator: combinator_from_db(&combinator_raw)?,
        conditions,
    })
}

fn upsert_rewrite_rule_on_connection(
    connection: &Connection,
    rule: &RewriteRule,
) -> Result<(), ProxyError> {
    let conditions_json = serde_json::to_string(&rule.conditions)
        .map_err(|error| ProxyError::Storage(format!("failed to serialize conditions: {error}")))?;
    let actions_json = serde_json::to_string(&rule.actions).map_err(|error| {
        ProxyError::Storage(format!("failed to serialize rewrite actions: {error}"))
    })?;
    connection.execute(
        "INSERT INTO rewrite_rules (id, name, enabled, sort_order, direction, stop_on_match, \
         combinator, conditions_json, actions_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) \
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, enabled = excluded.enabled, \
         sort_order = excluded.sort_order, direction = excluded.direction, \
         stop_on_match = excluded.stop_on_match, combinator = excluded.combinator, \
         conditions_json = excluded.conditions_json, actions_json = excluded.actions_json",
        params![
            rule.id.0,
            rule.name,
            bool_to_sql(rule.enabled),
            rule.sort_order,
            direction_to_db(rule.direction),
            bool_to_sql(rule.stop_on_match),
            combinator_to_db(rule.combinator),
            conditions_json,
            actions_json,
        ],
    )?;
    Ok(())
}

fn rewrite_rule_from_row(row: &Row<'_>) -> Result<RewriteRule, ProxyError> {
    let enabled_raw: i64 = row.get(2)?;
    let direction_raw: String = row.get(4)?;
    let stop_on_match_raw: i64 = row.get(5)?;
    let combinator_raw: String = row.get(6)?;
    let conditions_json: String = row.get(7)?;
    let actions_json: String = row.get(8)?;
    let conditions: Vec<Condition> = serde_json::from_str(&conditions_json)
        .map_err(|error| ProxyError::Storage(format!("invalid stored conditions JSON: {error}")))?;
    let actions: Vec<RewriteAction> = serde_json::from_str(&actions_json)
        .map_err(|error| ProxyError::Storage(format!("invalid stored actions JSON: {error}")))?;

    Ok(RewriteRule {
        id: RuleId(row.get(0)?),
        name: row.get(1)?,
        enabled: enabled_raw != 0,
        sort_order: row.get(3)?,
        direction: direction_from_db(&direction_raw)?,
        stop_on_match: stop_on_match_raw != 0,
        combinator: combinator_from_db(&combinator_raw)?,
        conditions,
        actions,
    })
}

fn reorder_rules_table(
    connection: &Connection,
    table_name: &str,
    ordered_ids: &[RuleId],
) -> Result<(), ProxyError> {
    let select_sql = format!("SELECT id FROM {table_name} ORDER BY sort_order ASC, id ASC");
    let existing_ids: Vec<String> = {
        let mut statement = connection.prepare(&select_sql)?;
        let mut rows = statement.query([])?;
        let mut ids = Vec::new();
        while let Some(row) = rows.next()? {
            ids.push(row.get(0)?);
        }
        ids
    };

    let existing_id_set: std::collections::HashSet<&str> =
        existing_ids.iter().map(String::as_str).collect();
    let mut assigned_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut final_order: Vec<String> = Vec::with_capacity(existing_ids.len());

    for rule_id in ordered_ids {
        if existing_id_set.contains(rule_id.0.as_str()) && assigned_ids.insert(rule_id.0.as_str()) {
            final_order.push(rule_id.0.clone());
        }
    }
    for existing_id in &existing_ids {
        if assigned_ids.insert(existing_id.as_str()) {
            final_order.push(existing_id.clone());
        }
    }

    let update_sql = format!("UPDATE {table_name} SET sort_order = ?1 WHERE id = ?2");
    for (index, rule_id) in final_order.iter().enumerate() {
        let sort_order = i32::try_from(index)
            .map_err(|_| ProxyError::Validation("too many rules to reorder".to_owned()))?;
        connection.execute(&update_sql, params![sort_order, rule_id])?;
    }

    Ok(())
}

fn websocket_sender_to_db(sender: WebSocketSender) -> &'static str {
    match sender {
        WebSocketSender::Client => "client",
        WebSocketSender::Server => "server",
    }
}

fn websocket_sender_from_db(value: &str) -> Result<WebSocketSender, ProxyError> {
    match value {
        "client" => Ok(WebSocketSender::Client),
        "server" => Ok(WebSocketSender::Server),
        other => Err(ProxyError::Storage(format!(
            "invalid stored WebSocket sender: {other}"
        ))),
    }
}

fn websocket_message_kind_to_db(kind: WebSocketMessageKind) -> &'static str {
    match kind {
        WebSocketMessageKind::Text => "text",
        WebSocketMessageKind::Binary => "binary",
        WebSocketMessageKind::Close => "close",
    }
}

fn websocket_message_kind_from_db(value: &str) -> Result<WebSocketMessageKind, ProxyError> {
    match value {
        "text" => Ok(WebSocketMessageKind::Text),
        "binary" => Ok(WebSocketMessageKind::Binary),
        "close" => Ok(WebSocketMessageKind::Close),
        other => Err(ProxyError::Storage(format!(
            "invalid stored WebSocket message kind: {other}"
        ))),
    }
}

fn direction_to_db(direction: Direction) -> &'static str {
    match direction {
        Direction::Request => "request",
        Direction::Response => "response",
    }
}

fn direction_from_db(value: &str) -> Result<Direction, ProxyError> {
    match value {
        "request" => Ok(Direction::Request),
        "response" => Ok(Direction::Response),
        other => Err(ProxyError::Storage(format!(
            "invalid stored rule direction: {other}"
        ))),
    }
}

fn rule_action_to_db(action: RuleActionMode) -> &'static str {
    match action {
        RuleActionMode::Include => "include",
        RuleActionMode::Exclude => "exclude",
    }
}

fn rule_action_from_db(value: &str) -> Result<RuleActionMode, ProxyError> {
    match value {
        "include" => Ok(RuleActionMode::Include),
        "exclude" => Ok(RuleActionMode::Exclude),
        other => Err(ProxyError::Storage(format!(
            "invalid stored rule action: {other}"
        ))),
    }
}

fn combinator_to_db(combinator: Combinator) -> &'static str {
    match combinator {
        Combinator::All => "all",
        Combinator::Any => "any",
    }
}

fn combinator_from_db(value: &str) -> Result<Combinator, ProxyError> {
    match value {
        "all" => Ok(Combinator::All),
        "any" => Ok(Combinator::Any),
        other => Err(ProxyError::Storage(format!(
            "invalid stored rule combinator: {other}"
        ))),
    }
}

// Databases and sessions written by older versions lack this column.
fn has_original_start_line_column(
    connection: &Connection,
    schema: &str,
) -> Result<bool, ProxyError> {
    let column_exists = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('flow_bodies', ?1) \
         WHERE name = 'original_start_line_json')",
        params![schema],
        |row| row.get(0),
    )?;
    Ok(column_exists)
}

fn add_original_start_line_column(connection: &Connection) -> Result<(), ProxyError> {
    if !has_original_start_line_column(connection, "main")? {
        connection.execute(
            "ALTER TABLE flow_bodies ADD COLUMN original_start_line_json TEXT",
            [],
        )?;
    }
    Ok(())
}

fn imported_table_exists(connection: &Connection, table: &str) -> Result<bool, ProxyError> {
    let table_marker: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM imported.sqlite_master WHERE type = 'table' AND name = ?1",
            params![table],
            |row| row.get(0),
        )
        .optional()?;
    Ok(table_marker.is_some())
}

fn delete_all_flows_on_connection(connection: &Connection) -> Result<(), ProxyError> {
    connection.execute("DELETE FROM flows_fts", [])?;
    connection.execute("DELETE FROM websocket_messages_fts", [])?;
    connection.execute("DELETE FROM flows", [])?;
    Ok(())
}

fn copy_attached_session(connection: &mut Connection) -> Result<(), ProxyError> {
    for table in REQUIRED_SESSION_TABLES {
        if !imported_table_exists(connection, table)? {
            return Err(ProxyError::Validation(format!(
                "session file is missing required table '{table}'"
            )));
        }
    }

    // Sessions exported by older versions have no WebSocket messages.
    let has_websocket_messages = imported_table_exists(connection, "websocket_messages")?
        && imported_table_exists(connection, "websocket_messages_fts")?;
    let imported_start_line = if has_original_start_line_column(connection, "imported")? {
        "original_start_line_json"
    } else {
        "NULL"
    };

    let transaction = connection.transaction()?;
    delete_all_flows_on_connection(&transaction)?;
    transaction.execute("DELETE FROM intercept_rules", [])?;
    transaction.execute("DELETE FROM rewrite_rules", [])?;
    transaction.execute("DELETE FROM app_config", [])?;

    transaction.execute(
        "INSERT INTO flows (id, started_at, method, scheme, host, port, path, query, protocol, \
         status, mime_type, req_bytes, res_bytes, ttfb_ms, total_ms, auto_modified, \
         manual_modified, dropped, error) SELECT id, started_at, method, scheme, host, port, \
         path, query, protocol, status, mime_type, req_bytes, res_bytes, ttfb_ms, total_ms, \
         auto_modified, manual_modified, dropped, error FROM imported.flows",
        [],
    )?;
    transaction.execute(
        &format!(
            "INSERT INTO flow_bodies (flow_id, req_headers_json, req_body, \
             req_headers_modified_json, req_body_modified, res_headers_json, res_body, \
             res_headers_modified_json, res_body_modified, matched_rule_ids_json, \
             original_start_line_json) \
             SELECT flow_id, req_headers_json, req_body, req_headers_modified_json, \
             req_body_modified, res_headers_json, res_body, res_headers_modified_json, \
             res_body_modified, matched_rule_ids_json, {imported_start_line} \
             FROM imported.flow_bodies"
        ),
        [],
    )?;
    transaction.execute(
        "INSERT INTO flows_fts (rowid, host, path, query, req_text, res_text) \
         SELECT rowid, host, path, query, req_text, res_text FROM imported.flows_fts",
        [],
    )?;
    if has_websocket_messages {
        transaction.execute(
            "INSERT INTO websocket_messages (id, flow_id, sender, kind, captured_at, size_bytes, \
             preview, payload) SELECT id, flow_id, sender, kind, captured_at, size_bytes, \
             preview, payload FROM imported.websocket_messages",
            [],
        )?;
        transaction.execute(
            "INSERT INTO websocket_messages_fts (rowid, message_text) \
             SELECT rowid, message_text FROM imported.websocket_messages_fts",
            [],
        )?;
    }
    transaction.execute(
        "INSERT INTO intercept_rules (id, name, enabled, sort_order, direction, action, \
         combinator, conditions_json) SELECT id, name, enabled, sort_order, direction, action, \
         combinator, conditions_json FROM imported.intercept_rules",
        [],
    )?;
    transaction.execute(
        "INSERT INTO rewrite_rules (id, name, enabled, sort_order, direction, stop_on_match, \
         combinator, conditions_json, actions_json) SELECT id, name, enabled, sort_order, \
         direction, stop_on_match, combinator, conditions_json, actions_json \
         FROM imported.rewrite_rules",
        [],
    )?;
    transaction.execute(
        "INSERT INTO app_config (id, config_json) SELECT id, config_json FROM imported.app_config",
        [],
    )?;
    transaction.execute(
        "INSERT OR REPLACE INTO metadata (key, value) SELECT key, value FROM imported.metadata",
        [],
    )?;

    transaction.commit()?;
    Ok(())
}

fn flow_id_to_sql(flow_id: FlowId) -> Result<i64, ProxyError> {
    i64::try_from(flow_id.0).map_err(|_| {
        ProxyError::Validation(format!(
            "flow id {} exceeds SQLite integer range",
            flow_id.0
        ))
    })
}

fn websocket_message_id_to_sql(message_id: WebSocketMessageId) -> Result<i64, ProxyError> {
    i64::try_from(message_id.0).map_err(|_| {
        ProxyError::Validation(format!(
            "WebSocket message id {} exceeds SQLite integer range",
            message_id.0
        ))
    })
}

fn flow_id_from_sql(raw: i64) -> Result<FlowId, ProxyError> {
    u64::try_from(raw)
        .map(FlowId)
        .map_err(|_| ProxyError::Storage(format!("negative flow id stored: {raw}")))
}

fn u16_from_sql(raw: i64, column: &str) -> Result<u16, ProxyError> {
    u16::try_from(raw).map_err(|_| {
        ProxyError::Storage(format!(
            "value {raw} in column '{column}' exceeds u16 range"
        ))
    })
}

fn optional_u16_from_sql(raw: Option<i64>, column: &str) -> Result<Option<u16>, ProxyError> {
    match raw {
        Some(value) => Ok(Some(u16_from_sql(value, column)?)),
        None => Ok(None),
    }
}

fn usize_from_sql(raw: i64, column: &str) -> Result<usize, ProxyError> {
    usize::try_from(raw).map_err(|_| {
        ProxyError::Storage(format!(
            "value {raw} in column '{column}' is outside usize range"
        ))
    })
}

fn u64_from_sql(raw: i64, column: &str) -> Result<u64, ProxyError> {
    u64::try_from(raw).map_err(|_| {
        ProxyError::Storage(format!(
            "value {raw} in column '{column}' is outside u64 range"
        ))
    })
}

fn optional_u64_from_sql(raw: Option<i64>, column: &str) -> Result<Option<u64>, ProxyError> {
    match raw {
        Some(value) => Ok(Some(u64_from_sql(value, column)?)),
        None => Ok(None),
    }
}

fn sql_from_usize(value: usize, field: &str) -> Result<i64, ProxyError> {
    i64::try_from(value).map_err(|_| {
        ProxyError::Storage(format!(
            "value {value} for '{field}' exceeds SQLite integer range"
        ))
    })
}

fn optional_u64_to_sql(value: Option<u64>, field: &str) -> Result<Option<i64>, ProxyError> {
    match value {
        Some(raw) => {
            let converted = i64::try_from(raw).map_err(|_| {
                ProxyError::Storage(format!(
                    "value {raw} for '{field}' exceeds SQLite integer range"
                ))
            })?;
            Ok(Some(converted))
        }
        None => Ok(None),
    }
}

fn bool_to_sql(value: bool) -> i64 {
    if value {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use rusqlite::params;
    use uuid::Uuid;

    use super::*;
    use crate::types::{
        ImpersonatedBrowser, ImpersonationConfig, ImpersonationProfile, JsonPatchOp,
        OriginalStartLine,
    };

    fn temp_file_path(prefix: &str, extension: &str) -> PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("{prefix}-{}.{extension}", Uuid::new_v4()));
        path
    }

    fn header(name: &str, value: &str) -> HttpHeader {
        HttpHeader {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn make_flow(
        id: u64,
        host: &str,
        method: &str,
        status: Option<u16>,
        path: &str,
        query: Option<&str>,
        request_text: &str,
        response_text: &str,
        auto_modified: bool,
        manual_modified: bool,
    ) -> FlowDetail {
        let request_headers = vec![header("Content-Type", "application/json")];
        let response_headers = vec![header("Content-Type", "application/json")];
        let request_original =
            FlowMessageSnapshot::from_parts(request_headers, request_text.as_bytes());
        let response_original = if status.is_some() {
            Some(FlowMessageSnapshot::from_parts(
                response_headers,
                response_text.as_bytes(),
            ))
        } else {
            None
        };

        FlowDetail {
            summary: FlowSummary {
                id: FlowId(id),
                started_at_ms: 1_700_000_000_000 + id as i64,
                method: method.to_owned(),
                scheme: "https".to_owned(),
                host: host.to_owned(),
                port: 443,
                path: path.to_owned(),
                query: query.map(str::to_owned),
                protocol: "HTTP/1.1".to_owned(),
                status,
                mime_type: Some("application/json".to_owned()),
                request_bytes: request_text.len(),
                response_bytes: response_text.len(),
                ttfb_ms: Some(12),
                total_ms: Some(45),
                auto_modified,
                manual_modified,
                dropped: false,
                error: None,
            },
            original_start_line: Some(OriginalStartLine {
                method: "PATCH".to_owned(),
                url: format!("https://{host}/before-edit"),
                status: Some(418),
            }),
            request_original,
            request_modified: None,
            response_original,
            response_modified: None,
            matched_rule_ids: vec![RuleId(format!("rule-{id}"))],
        }
    }

    fn sample_flow(id: u64) -> FlowDetail {
        make_flow(
            id,
            "api.example.com",
            "POST",
            Some(200),
            "/v1/users",
            Some("role=admin"),
            "{\"name\":\"alice\"}",
            "{\"active\":true}",
            false,
            false,
        )
    }

    fn read_raw_blob(storage: &Storage, flow_id: u64, column: &str) -> Vec<u8> {
        let connection = storage.lock_connection().expect("lock connection");
        let sql = format!("SELECT {column} FROM flow_bodies WHERE flow_id = ?1");
        connection
            .query_row(&sql, params![flow_id as i64], |row| row.get(0))
            .expect("read raw blob")
    }

    fn unlock_file_paths(db_path: &Path) -> Vec<PathBuf> {
        let mut paths = vec![db_path.to_path_buf()];
        let mut wal = db_path.as_os_str().to_os_string();
        wal.push("-wal");
        paths.push(PathBuf::from(wal));
        let mut shm = db_path.as_os_str().to_os_string();
        shm.push("-shm");
        paths.push(PathBuf::from(shm));
        paths
    }

    fn valid_request_rewrite_rule() -> RewriteRule {
        RewriteRule {
            id: RuleId("rewrite-req".to_owned()),
            name: "Request rewrite".to_owned(),
            enabled: true,
            sort_order: 10,
            direction: Direction::Request,
            stop_on_match: true,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: crate::types::ConditionField::Header,
                header_name: Some("X-Test".to_owned()),
                match_mode: crate::types::MatchMode::Contains,
                value: "abc".to_owned(),
                case_sensitive: false,
                negate: false,
            }],
            actions: vec![
                RewriteAction::SetHeader {
                    name: "X-A".to_owned(),
                    value: "1".to_owned(),
                },
                RewriteAction::AddHeader {
                    name: "X-B".to_owned(),
                    value: "2".to_owned(),
                },
                RewriteAction::RemoveHeader {
                    name: "X-C".to_owned(),
                },
                RewriteAction::ReplaceInHeader {
                    name: "X-D".to_owned(),
                    pattern: "a".to_owned(),
                    replacement: "b".to_owned(),
                    is_regex: false,
                },
                RewriteAction::RewritePath {
                    pattern: "/v1".to_owned(),
                    replacement: "/v2".to_owned(),
                    is_regex: false,
                },
                RewriteAction::SetQueryParam {
                    key: "p".to_owned(),
                    value: "1".to_owned(),
                },
                RewriteAction::RemoveQueryParam {
                    key: "old".to_owned(),
                },
                RewriteAction::ReplaceBody {
                    pattern: "old".to_owned(),
                    replacement: "new".to_owned(),
                    is_regex: true,
                },
                RewriteAction::MockResponse {
                    status: 200,
                    headers: vec![header("Content-Type", "text/plain")],
                    body: "ok".to_owned(),
                },
            ],
        }
    }

    fn valid_response_rewrite_rule() -> RewriteRule {
        RewriteRule {
            id: RuleId("rewrite-res".to_owned()),
            name: "Response rewrite".to_owned(),
            enabled: false,
            sort_order: 5,
            direction: Direction::Response,
            stop_on_match: false,
            combinator: Combinator::Any,
            conditions: vec![Condition {
                field: crate::types::ConditionField::StatusCode,
                header_name: None,
                match_mode: crate::types::MatchMode::Exact,
                value: "200".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
            actions: vec![
                RewriteAction::PatchJson {
                    pointer: "/a/0".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("true".to_owned()),
                },
                RewriteAction::SetStatus { code: 201 },
            ],
        }
    }

    #[test]
    fn in_memory_database_seeds_defaults() {
        let storage = Storage::open_in_memory().expect("open memory storage");

        let intercept_rules = storage
            .list_intercept_rules()
            .expect("list intercept rules");
        assert_eq!(intercept_rules.len(), 2);
        assert_eq!(
            intercept_rules[0].id,
            RuleId("default-static-assets-request".to_owned())
        );
        assert_eq!(
            intercept_rules[1].id,
            RuleId("default-static-assets-response".to_owned())
        );
        assert!(storage
            .list_rewrite_rules()
            .expect("list rewrite rules")
            .is_empty());
        assert_eq!(storage.count_flows().expect("count flows"), 0);
        assert_eq!(
            storage.load_config().expect("load config"),
            ProxyConfig::default()
        );
    }

    #[test]
    fn insert_and_get_flow_detail_round_trips_all_fields() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let mut flow = sample_flow(1);
        let flow_id = FlowId(1);
        flow.request_modified = Some(FlowMessageSnapshot::from_parts(
            vec![header("Content-Type", "text/plain")],
            b"modified request",
        ));
        flow.response_modified = Some(FlowMessageSnapshot::from_parts(
            vec![header("Content-Type", "text/plain")],
            b"modified response body",
        ));
        flow.matched_rule_ids = vec![RuleId("rule-a".to_owned()), RuleId("rule-b".to_owned())];

        storage.insert_flow(&flow).expect("insert flow");
        assert_eq!(storage.count_flows().expect("count flows"), 1);

        let loaded = storage
            .get_flow_detail(flow_id)
            .expect("get flow detail")
            .expect("flow exists");
        assert_eq!(loaded, flow);
        assert!(storage
            .get_flow_detail(FlowId(2))
            .expect("missing flow lookup")
            .is_none());
    }

    #[test]
    fn insert_flow_handles_binary_modified_snapshots() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let mut flow = sample_flow(1);
        let binary_payload = vec![0_u8, 159, 146, 150, 0, 255];
        flow.response_modified = Some(FlowMessageSnapshot::from_parts(
            vec![header("Content-Type", "application/octet-stream")],
            &binary_payload,
        ));

        storage.insert_flow(&flow).expect("insert flow");
        let loaded = storage
            .get_flow_detail(FlowId(1))
            .expect("get flow detail")
            .expect("flow exists");
        assert_eq!(loaded, flow);
        let modified = loaded.response_modified.expect("modified snapshot");
        assert!(modified.is_binary);
        assert!(modified.body_text.is_none());
        assert_eq!(modified.body_bytes().expect("decode body"), binary_payload);
    }

    #[test]
    fn stored_body_blobs_are_zstd_compressed_transparently() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let large_request = "hello-compressible-body ".repeat(200);
        let large_response = "response-compressible-body ".repeat(200);
        let flow = make_flow(
            1,
            "api.example.com",
            "POST",
            Some(200),
            "/upload",
            None,
            &large_request,
            &large_response,
            false,
            false,
        );

        storage.insert_flow(&flow).expect("insert flow");

        let raw_request_blob = read_raw_blob(&storage, 1, "req_body");
        assert_ne!(raw_request_blob, large_request.as_bytes());
        assert_eq!(
            zstd::stream::decode_all(raw_request_blob.as_slice()).expect("decode zstd request"),
            large_request.as_bytes()
        );

        let raw_response_blob = read_raw_blob(&storage, 1, "res_body");
        assert_ne!(raw_response_blob, large_response.as_bytes());
        assert_eq!(
            zstd::stream::decode_all(raw_response_blob.as_slice()).expect("decode zstd response"),
            large_response.as_bytes()
        );

        let loaded = storage
            .get_flow_detail(FlowId(1))
            .expect("get detail")
            .expect("exists");
        assert_eq!(
            loaded.request_original.body_text.as_deref(),
            Some(large_request.as_str())
        );
        assert_eq!(
            loaded
                .response_original
                .expect("response")
                .body_text
                .as_deref(),
            Some(large_response.as_str())
        );
    }

    #[test]
    fn update_flow_response_updates_summary_bodies_and_fts() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let mut flow = make_flow(
            1,
            "api.example.com",
            "GET",
            None,
            "/pending",
            None,
            "request-marker",
            "",
            false,
            false,
        );
        storage.insert_flow(&flow).expect("insert initial flow");

        flow.summary.status = Some(201);
        flow.summary.response_bytes = 30;
        flow.summary.mime_type = Some("text/plain".to_owned());
        flow.summary.ttfb_ms = Some(25);
        flow.summary.total_ms = Some(80);
        flow.summary.auto_modified = true;
        flow.summary.manual_modified = true;
        flow.response_original = Some(FlowMessageSnapshot::from_parts(
            vec![header("Content-Type", "text/plain")],
            b"updated-response-marker",
        ));
        flow.response_modified = Some(FlowMessageSnapshot::from_parts(
            vec![header("Content-Type", "text/plain")],
            b"modified-response-marker",
        ));
        flow.matched_rule_ids = vec![RuleId("rewrite-a".to_owned())];

        storage.update_flow_response(&flow).expect("update flow");

        let loaded = storage
            .get_flow_detail(FlowId(1))
            .expect("get detail")
            .expect("exists");
        assert_eq!(loaded, flow);

        let original_search = storage
            .query_flows(&FlowQuery {
                search: Some("updated-response-marker".to_owned()),
                ..FlowQuery::default()
            })
            .expect("search original response");
        assert_eq!(original_search.len(), 1);
        assert_eq!(original_search[0].id, FlowId(1));

        let modified_search = storage
            .query_flows(&FlowQuery {
                search: Some("modified-response-marker".to_owned()),
                ..FlowQuery::default()
            })
            .expect("search modified response");
        assert_eq!(modified_search.len(), 1);

        let missing_update = make_flow(
            99,
            "api.example.com",
            "GET",
            Some(200),
            "/missing",
            None,
            "",
            "",
            false,
            false,
        );
        let error = storage
            .update_flow_response(&missing_update)
            .expect_err("missing flow update");
        assert!(matches!(error, ProxyError::Storage(_)));
    }

    #[test]
    fn query_flows_filters_searches_and_paginates() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let flows = vec![
            make_flow(
                1,
                "api.example.com",
                "GET",
                Some(200),
                "/v1/a",
                None,
                "alpha-token",
                "one",
                false,
                false,
            ),
            make_flow(
                2,
                "cdn.other.org",
                "POST",
                Some(404),
                "/v2/b",
                None,
                "two",
                "beta-token",
                true,
                false,
            ),
            make_flow(
                3,
                "api.example.com",
                "GET",
                Some(503),
                "/v3/c",
                Some("debug=yes"),
                "three",
                "three",
                false,
                true,
            ),
            make_flow(
                4,
                "api.example.com",
                "DELETE",
                None,
                "/v4/d",
                None,
                "four",
                "",
                false,
                false,
            ),
        ];
        for flow in &flows {
            storage.insert_flow(flow).expect("insert flow");
        }

        let all = storage
            .query_flows(&FlowQuery::default())
            .expect("query all");
        let all_ids: Vec<u64> = all.iter().map(|summary| summary.id.0).collect();
        assert_eq!(all_ids, vec![4, 3, 2, 1]);

        let first_page = storage
            .query_flows(&FlowQuery {
                limit: 2,
                ..FlowQuery::default()
            })
            .expect("first page");
        assert_eq!(
            first_page
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![4, 3]
        );
        let second_page = storage
            .query_flows(&FlowQuery {
                limit: 2,
                before_id: Some(FlowId(3)),
                ..FlowQuery::default()
            })
            .expect("second page");
        assert_eq!(
            second_page
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![2, 1]
        );
        let older_from_host = storage
            .query_flows(&FlowQuery {
                host: Some("example".to_owned()),
                before_id: Some(FlowId(4)),
                ..FlowQuery::default()
            })
            .expect("older flows from host");
        assert_eq!(
            older_from_host
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3, 1]
        );

        let by_host = storage
            .query_flows(&FlowQuery {
                host: Some("example".to_owned()),
                ..FlowQuery::default()
            })
            .expect("host filter");
        assert_eq!(
            by_host
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![4, 3, 1]
        );

        let by_method = storage
            .query_flows(&FlowQuery {
                method: Some("get".to_owned()),
                ..FlowQuery::default()
            })
            .expect("method filter");
        assert_eq!(
            by_method
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3, 1]
        );

        let two_xx = storage
            .query_flows(&FlowQuery {
                status_class: Some(StatusClass::TwoXx),
                ..FlowQuery::default()
            })
            .expect("2xx filter");
        assert_eq!(
            two_xx
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![1]
        );

        let four_xx = storage
            .query_flows(&FlowQuery {
                status_class: Some(StatusClass::FourXx),
                ..FlowQuery::default()
            })
            .expect("4xx filter");
        assert_eq!(
            four_xx
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![2]
        );

        let five_xx = storage
            .query_flows(&FlowQuery {
                status_class: Some(StatusClass::FiveXx),
                ..FlowQuery::default()
            })
            .expect("5xx filter");
        assert_eq!(
            five_xx
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3]
        );

        let three_xx = storage
            .query_flows(&FlowQuery {
                status_class: Some(StatusClass::ThreeXx),
                ..FlowQuery::default()
            })
            .expect("3xx filter");
        assert!(three_xx.is_empty());

        let modified_only = storage
            .query_flows(&FlowQuery {
                modified_only: true,
                ..FlowQuery::default()
            })
            .expect("modified filter");
        assert_eq!(
            modified_only
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3, 2]
        );

        let combined = storage
            .query_flows(&FlowQuery {
                host: Some("api.example.com".to_owned()),
                method: Some("GET".to_owned()),
                status_class: Some(StatusClass::FiveXx),
                ..FlowQuery::default()
            })
            .expect("combined filters");
        assert_eq!(
            combined
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3]
        );

        let request_search = storage
            .query_flows(&FlowQuery {
                search: Some("alpha-token".to_owned()),
                ..FlowQuery::default()
            })
            .expect("request text search");
        assert_eq!(
            request_search
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![1]
        );

        let response_search = storage
            .query_flows(&FlowQuery {
                search: Some("beta-token".to_owned()),
                ..FlowQuery::default()
            })
            .expect("response text search");
        assert_eq!(
            response_search
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![2]
        );

        let host_search = storage
            .query_flows(&FlowQuery {
                search: Some("api.example.com".to_owned()),
                ..FlowQuery::default()
            })
            .expect("host search");
        assert_eq!(
            host_search
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![4, 3, 1]
        );

        let query_search = storage
            .query_flows(&FlowQuery {
                search: Some("debug=yes".to_owned()),
                ..FlowQuery::default()
            })
            .expect("query search");
        assert_eq!(
            query_search
                .iter()
                .map(|summary| summary.id.0)
                .collect::<Vec<_>>(),
            vec![3]
        );

        let punctuation_only = storage
            .query_flows(&FlowQuery {
                search: Some("---".to_owned()),
                ..FlowQuery::default()
            })
            .expect("punctuation search");
        assert!(punctuation_only.is_empty());

        let malformed_search = storage
            .query_flows(&FlowQuery {
                search: Some("\"unclosed".to_owned()),
                ..FlowQuery::default()
            })
            .expect("malformed fts input should not error");
        assert!(malformed_search.is_empty());
    }

    #[test]
    fn host_filter_escapes_like_wildcards() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        storage
            .insert_flow(&make_flow(
                1,
                "a_b.example.com",
                "GET",
                Some(200),
                "/",
                None,
                "one",
                "one",
                false,
                false,
            ))
            .expect("insert underscore host");
        storage
            .insert_flow(&make_flow(
                2,
                "axb.example.com",
                "GET",
                Some(200),
                "/",
                None,
                "two",
                "two",
                false,
                false,
            ))
            .expect("insert wildcard-like host");

        let filtered = storage
            .query_flows(&FlowQuery {
                host: Some("a_b".to_owned()),
                ..FlowQuery::default()
            })
            .expect("filter host with underscore");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, FlowId(1));
    }

    #[test]
    fn delete_flow_and_clear_history_remove_bodies_and_fts() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        storage
            .insert_flow(&make_flow(
                1,
                "api.example.com",
                "GET",
                Some(200),
                "/",
                None,
                "unique-delete-token",
                "",
                false,
                false,
            ))
            .expect("insert flow 1");
        storage
            .insert_flow(&make_flow(
                2,
                "api.example.com",
                "GET",
                Some(200),
                "/",
                None,
                "keep-token",
                "",
                false,
                false,
            ))
            .expect("insert flow 2");

        assert!(storage.delete_flow(FlowId(1)).expect("delete flow"));
        assert!(!storage
            .delete_flow(FlowId(99))
            .expect("delete missing flow"));
        assert_eq!(storage.count_flows().expect("count flows"), 1);
        assert!(storage
            .get_flow_detail(FlowId(1))
            .expect("get deleted flow")
            .is_none());

        let body_count: i64 = storage
            .lock_connection()
            .expect("lock")
            .query_row(
                "SELECT COUNT(*) FROM flow_bodies WHERE flow_id = 1",
                [],
                |row| row.get(0),
            )
            .expect("count body rows");
        assert_eq!(body_count, 0);

        let search_deleted = storage
            .query_flows(&FlowQuery {
                search: Some("unique-delete-token".to_owned()),
                ..FlowQuery::default()
            })
            .expect("search deleted");
        assert!(search_deleted.is_empty());

        let custom_config = ProxyConfig {
            listen_port: 9090,
            intercept_enabled: true,
            ..ProxyConfig::default()
        };
        storage.save_config(&custom_config).expect("save config");

        storage.clear_history().expect("clear history");
        assert_eq!(storage.count_flows().expect("count after clear"), 0);
        assert!(storage
            .query_flows(&FlowQuery::default())
            .expect("query after clear")
            .is_empty());
        assert_eq!(
            storage.list_intercept_rules().expect("rules intact").len(),
            2
        );
        assert_eq!(storage.load_config().expect("config intact"), custom_config);
    }

    #[test]
    fn file_storage_persists_data_and_does_not_reseed_deleted_rules() {
        let db_path = temp_file_path("mandar-storage", "sqlite");

        {
            let storage = Storage::open_file(&db_path).expect("open file storage");
            {
                let connection = storage.lock_connection().expect("lock connection");
                let journal_mode: String = connection
                    .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                    .expect("journal mode");
                assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
                let foreign_keys: i64 = connection
                    .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
                    .expect("foreign keys");
                assert_eq!(foreign_keys, 1);
                let synchronous: i64 = connection
                    .query_row("PRAGMA synchronous", [], |row| row.get(0))
                    .expect("synchronous");
                assert_eq!(synchronous, 1);
            }

            let defaults = storage.list_intercept_rules().expect("list defaults");
            assert_eq!(defaults.len(), 2);
            for rule in defaults {
                assert!(storage
                    .delete_intercept_rule(&rule.id)
                    .expect("delete default"));
            }
            assert!(storage
                .list_intercept_rules()
                .expect("list after delete")
                .is_empty());

            storage
                .save_rewrite_rule(&valid_request_rewrite_rule())
                .expect("save rewrite rule");
            storage
                .save_config(&ProxyConfig {
                    listen_port: 9090,
                    intercept_enabled: true,
                    ..ProxyConfig::default()
                })
                .expect("save config");
            storage.insert_flow(&sample_flow(1)).expect("insert flow");
        }

        {
            let reopened = Storage::open_file(&db_path).expect("reopen file storage");
            assert!(reopened
                .list_intercept_rules()
                .expect("list intercept rules after reopen")
                .is_empty());
            assert_eq!(
                reopened
                    .list_rewrite_rules()
                    .expect("rewrite rules persisted"),
                vec![valid_request_rewrite_rule()]
            );
            assert_eq!(
                reopened.load_config().expect("config persisted"),
                ProxyConfig {
                    listen_port: 9090,
                    intercept_enabled: true,
                    ..ProxyConfig::default()
                }
            );
            assert_eq!(reopened.count_flows().expect("flow persisted"), 1);
        }

        for path in unlock_file_paths(&db_path) {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn intercept_rule_crud_and_reorder() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let custom_rule = InterceptRule {
            id: RuleId("custom".to_owned()),
            name: "Custom include".to_owned(),
            enabled: true,
            sort_order: 10,
            direction: Direction::Request,
            action: RuleActionMode::Include,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: crate::types::ConditionField::Host,
                header_name: None,
                match_mode: crate::types::MatchMode::Glob,
                value: "*.example.com".to_owned(),
                case_sensitive: false,
                negate: false,
            }],
        };
        storage
            .save_intercept_rule(&custom_rule)
            .expect("save custom rule");

        let listed = storage.list_intercept_rules().expect("list rules");
        assert_eq!(listed.len(), 3);
        let stored = listed
            .iter()
            .find(|rule| rule.id == custom_rule.id)
            .expect("custom rule stored");
        assert_eq!(stored, &custom_rule);

        let updated_rule = InterceptRule {
            name: "Updated include".to_owned(),
            enabled: false,
            sort_order: 15,
            ..custom_rule.clone()
        };
        storage
            .save_intercept_rule(&updated_rule)
            .expect("update custom rule");
        let listed = storage.list_intercept_rules().expect("list updated rules");
        assert_eq!(listed.len(), 3);
        let stored = listed
            .iter()
            .find(|rule| rule.id == custom_rule.id)
            .expect("updated rule stored");
        assert_eq!(stored, &updated_rule);

        let rule_a = InterceptRule {
            id: RuleId("a".to_owned()),
            sort_order: 20,
            ..custom_rule.clone()
        };
        let rule_b = InterceptRule {
            id: RuleId("b".to_owned()),
            sort_order: 30,
            ..custom_rule.clone()
        };
        let rule_c = InterceptRule {
            id: RuleId("c".to_owned()),
            sort_order: 40,
            ..custom_rule.clone()
        };
        storage.save_intercept_rule(&rule_a).expect("save a");
        storage.save_intercept_rule(&rule_b).expect("save b");
        storage.save_intercept_rule(&rule_c).expect("save c");

        storage
            .reorder_intercept_rules(&[
                RuleId("c".to_owned()),
                RuleId("b".to_owned()),
                RuleId("a".to_owned()),
            ])
            .expect("reorder rules");
        let reordered = storage.list_intercept_rules().expect("list reordered");
        let reordered_ids: Vec<String> = reordered
            .iter()
            .take(3)
            .map(|rule| rule.id.0.clone())
            .collect();
        assert_eq!(reordered_ids, vec!["c", "b", "a"]);

        assert!(storage.delete_intercept_rule(&rule_c.id).expect("delete c"));
        assert!(!storage
            .delete_intercept_rule(&rule_c.id)
            .expect("delete missing c"));

        let invalid_rule = InterceptRule {
            id: RuleId("bad".to_owned()),
            name: "Bad regex".to_owned(),
            conditions: vec![Condition {
                field: crate::types::ConditionField::Path,
                header_name: None,
                match_mode: crate::types::MatchMode::Regex,
                value: "([a-z".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
            ..custom_rule
        };
        let error = storage
            .save_intercept_rule(&invalid_rule)
            .expect_err("invalid rule rejected");
        assert!(matches!(error, ProxyError::InvalidRegex(_)));
    }

    #[test]
    fn rewrite_rule_crud_reorder_and_validation() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        let request_rule = valid_request_rewrite_rule();
        let response_rule = valid_response_rewrite_rule();
        storage
            .save_rewrite_rule(&request_rule)
            .expect("save request rule");
        storage
            .save_rewrite_rule(&response_rule)
            .expect("save response rule");

        let listed = storage.list_rewrite_rules().expect("list rewrite rules");
        assert_eq!(listed, vec![response_rule.clone(), request_rule.clone()]);

        let updated = RewriteRule {
            name: "Updated request rewrite".to_owned(),
            enabled: false,
            stop_on_match: false,
            actions: vec![RewriteAction::RemoveQueryParam {
                key: "old".to_owned(),
            }],
            ..request_rule.clone()
        };
        storage
            .save_rewrite_rule(&updated)
            .expect("update request rule");
        let listed = storage
            .list_rewrite_rules()
            .expect("list updated rewrite rules");
        assert_eq!(listed.len(), 2);
        let stored = listed
            .iter()
            .find(|rule| rule.id == request_rule.id)
            .expect("updated rewrite rule stored");
        assert_eq!(stored, &updated);

        storage
            .reorder_rewrite_rules(&[
                RuleId("rewrite-req".to_owned()),
                RuleId("rewrite-res".to_owned()),
            ])
            .expect("reorder rewrite rules");
        let reordered = storage
            .list_rewrite_rules()
            .expect("list reordered rewrite rules");
        assert_eq!(
            reordered
                .iter()
                .map(|rule| rule.id.0.clone())
                .collect::<Vec<_>>(),
            vec!["rewrite-req", "rewrite-res"]
        );

        assert!(storage
            .delete_rewrite_rule(&response_rule.id)
            .expect("delete response rule"));
        assert!(!storage
            .delete_rewrite_rule(&response_rule.id)
            .expect("delete missing response rule"));

        let invalid_empty = RewriteRule {
            name: "  ".to_owned(),
            ..valid_request_rewrite_rule()
        };
        assert!(matches!(
            storage.save_rewrite_rule(&invalid_empty),
            Err(ProxyError::InvalidRule(_))
        ));

        let invalid_status_direction = RewriteRule {
            id: RuleId("bad-status".to_owned()),
            direction: Direction::Request,
            actions: vec![RewriteAction::SetStatus { code: 200 }],
            ..valid_response_rewrite_rule()
        };
        assert!(matches!(
            storage.save_rewrite_rule(&invalid_status_direction),
            Err(ProxyError::InvalidRule(_))
        ));

        let invalid_pointer = RewriteRule {
            id: RuleId("bad-pointer".to_owned()),
            direction: Direction::Response,
            actions: vec![RewriteAction::PatchJson {
                pointer: "missing-slash".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("1".to_owned()),
            }],
            ..valid_response_rewrite_rule()
        };
        assert!(matches!(
            storage.save_rewrite_rule(&invalid_pointer),
            Err(ProxyError::InvalidJsonPointer(_))
        ));
    }

    #[test]
    fn config_save_and_load_round_trip_and_validation() {
        let storage = Storage::open_in_memory().expect("open memory storage");
        assert_eq!(
            storage.load_config().expect("default config"),
            ProxyConfig::default()
        );

        let custom = ProxyConfig {
            listen_host: "0.0.0.0".to_owned(),
            listen_port: 8888,
            max_body_capture_bytes: 2 * 1024 * 1024,
            allow_insecure_upstream_tls: true,
            tls_passthrough_hosts: vec!["pinned.example.com".to_owned()],
            intercept_enabled: true,
            impersonation: ImpersonationConfig {
                enabled: true,
                browser: ImpersonatedBrowser::Profile {
                    profile: ImpersonationProfile::Firefox160,
                },
            },
        };
        storage.save_config(&custom).expect("save custom config");
        assert_eq!(storage.load_config().expect("load custom config"), custom);

        let invalid_port = ProxyConfig {
            listen_port: 0,
            ..custom.clone()
        };
        assert!(matches!(
            storage.save_config(&invalid_port),
            Err(ProxyError::Validation(_))
        ));

        let invalid_host = ProxyConfig {
            listen_host: "   ".to_owned(),
            ..custom.clone()
        };
        assert!(matches!(
            storage.save_config(&invalid_host),
            Err(ProxyError::Validation(_))
        ));

        let invalid_capture = ProxyConfig {
            max_body_capture_bytes: 0,
            ..custom.clone()
        };
        assert!(matches!(
            storage.save_config(&invalid_capture),
            Err(ProxyError::Validation(_))
        ));

        assert_eq!(storage.load_config().expect("config unchanged"), custom);
    }

    #[test]
    fn export_and_import_session_round_trip() {
        let session_path = temp_file_path("mandar-session", "mandar");
        let source = Storage::open_in_memory().expect("open source storage");

        for rule in source.list_intercept_rules().expect("list defaults") {
            source
                .delete_intercept_rule(&rule.id)
                .expect("delete default rule");
        }
        let custom_intercept_rule = InterceptRule {
            id: RuleId("session-include".to_owned()),
            name: "Session include".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            action: RuleActionMode::Include,
            combinator: Combinator::Any,
            conditions: vec![Condition {
                field: crate::types::ConditionField::Host,
                header_name: None,
                match_mode: crate::types::MatchMode::Exact,
                value: "session.example.com".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
        };
        source
            .save_intercept_rule(&custom_intercept_rule)
            .expect("save custom intercept rule");
        source
            .save_rewrite_rule(&valid_request_rewrite_rule())
            .expect("save rewrite rule");
        let custom_config = ProxyConfig {
            listen_port: 8181,
            intercept_enabled: true,
            ..ProxyConfig::default()
        };
        source.save_config(&custom_config).expect("save config");

        let mut first_flow = sample_flow(1);
        first_flow.matched_rule_ids = vec![RuleId("rule-a".to_owned())];
        let second_flow = make_flow(
            2,
            "cdn.other.org",
            "GET",
            Some(404),
            "/session-token-path",
            None,
            "session-request-marker",
            "session-response-marker",
            true,
            false,
        );
        source.insert_flow(&first_flow).expect("insert flow 1");
        source.insert_flow(&second_flow).expect("insert flow 2");

        source
            .export_session(&session_path)
            .expect("export session");
        assert!(session_path.exists());
        source
            .export_session(&session_path)
            .expect("overwrite export session");

        let target = Storage::open_in_memory().expect("open target storage");
        target
            .insert_flow(&make_flow(
                99,
                "target.example.com",
                "GET",
                Some(200),
                "/",
                None,
                "target-only-marker",
                "",
                false,
                false,
            ))
            .expect("insert target flow");

        target
            .import_session(&session_path)
            .expect("import session");

        assert_eq!(target.count_flows().expect("count after import"), 2);
        assert_eq!(
            target
                .get_flow_detail(FlowId(1))
                .expect("get imported flow 1")
                .expect("flow 1 exists"),
            first_flow
        );
        assert_eq!(
            target
                .get_flow_detail(FlowId(2))
                .expect("get imported flow 2")
                .expect("flow 2 exists"),
            second_flow
        );
        assert!(target
            .get_flow_detail(FlowId(99))
            .expect("get old target flow")
            .is_none());
        assert!(target
            .query_flows(&FlowQuery {
                search: Some("target-only-marker".to_owned()),
                ..FlowQuery::default()
            })
            .expect("search old target")
            .is_empty());
        let session_search = target
            .query_flows(&FlowQuery {
                search: Some("session-response-marker".to_owned()),
                ..FlowQuery::default()
            })
            .expect("search imported response");
        assert_eq!(session_search.len(), 1);
        assert_eq!(session_search[0].id, FlowId(2));

        assert_eq!(
            target
                .list_intercept_rules()
                .expect("imported intercept rules"),
            vec![custom_intercept_rule]
        );
        assert_eq!(
            target.list_rewrite_rules().expect("imported rewrite rules"),
            vec![valid_request_rewrite_rule()]
        );
        assert_eq!(
            target.load_config().expect("imported config"),
            custom_config
        );

        let missing_path = temp_file_path("mandar-missing", "mandar");
        let missing_error = target
            .import_session(&missing_path)
            .expect_err("missing session");
        assert!(matches!(missing_error, ProxyError::Validation(_)));
        assert_eq!(target.count_flows().expect("count unchanged"), 2);

        let invalid_path = temp_file_path("mandar-invalid", "mandar");
        std::fs::write(&invalid_path, b"not a sqlite database").expect("write invalid file");
        let invalid_error = target
            .import_session(&invalid_path)
            .expect_err("invalid session");
        assert!(matches!(
            invalid_error,
            ProxyError::Storage(_) | ProxyError::Validation(_)
        ));
        assert_eq!(target.count_flows().expect("count still unchanged"), 2);

        let _ = std::fs::remove_file(&session_path);
        let _ = std::fs::remove_file(&invalid_path);
    }

    fn websocket_message(
        sender: WebSocketSender,
        kind: WebSocketMessageKind,
        payload: &[u8],
    ) -> CapturedWebSocketMessage {
        CapturedWebSocketMessage {
            sender,
            kind,
            captured_at_ms: 1_700_000_000_500,
            payload: payload.to_vec(),
            size_bytes: payload.len(),
        }
    }

    fn search_flow_ids(storage: &Storage, search: &str) -> Vec<u64> {
        let query = FlowQuery {
            search: Some(search.to_owned()),
            ..FlowQuery::default()
        };
        let flows = storage.query_flows(&query).expect("search flows");
        flows.into_iter().map(|flow| flow.id.0).collect()
    }

    fn count_searchable_messages(storage: &Storage) -> i64 {
        let connection = storage.lock_connection().expect("lock connection");
        connection
            .query_row("SELECT COUNT(*) FROM websocket_messages_fts", [], |row| {
                row.get(0)
            })
            .expect("count searchable messages")
    }

    #[test]
    fn websocket_messages_are_listed_searchable_and_counted() {
        let storage = Storage::open_in_memory().expect("open storage");
        let flow = sample_flow(1);
        let flow_key = WebSocketFlowKey::from(&flow.summary);
        storage.insert_flow(&flow).expect("insert flow");
        storage.insert_flow(&sample_flow(2)).expect("insert flow");

        let long_text = "é".repeat(500);
        let mut truncated = websocket_message(
            WebSocketSender::Server,
            WebSocketMessageKind::Text,
            long_text.as_bytes(),
        );
        truncated.size_bytes = 5000;
        let updated_flow = storage
            .append_websocket_messages(
                flow_key,
                &[
                    websocket_message(
                        WebSocketSender::Client,
                        WebSocketMessageKind::Text,
                        b"hello needle",
                    ),
                    websocket_message(
                        WebSocketSender::Server,
                        WebSocketMessageKind::Binary,
                        &[0, 255, 16],
                    ),
                    websocket_message(
                        WebSocketSender::Server,
                        WebSocketMessageKind::Binary,
                        b"{\"ok\":1}",
                    ),
                    truncated,
                ],
            )
            .expect("append messages")
            .expect("flow exists");
        assert_eq!(
            updated_flow.request_bytes,
            flow.summary.request_bytes + "hello needle".len()
        );
        assert_eq!(
            updated_flow.response_bytes,
            flow.summary.response_bytes + 3 + 8 + 5000
        );

        let page = storage
            .list_websocket_messages(FlowId(1), None)
            .expect("list messages");
        assert!(!page.has_more);
        let previews: Vec<&str> = page
            .messages
            .iter()
            .map(|message| message.preview.as_str())
            .collect();
        assert_eq!(previews[..3], ["hello needle", "00 ff 10", "{\"ok\":1}"]);
        assert_eq!(
            previews[3].chars().count(),
            WEBSOCKET_TEXT_PREVIEW_CHARACTERS
        );

        let newer_page = storage
            .list_websocket_messages(FlowId(1), Some(page.messages[2].id))
            .expect("list newer messages");
        assert_eq!(newer_page.messages, page.messages[3..]);

        let load = |index: usize| {
            storage
                .get_websocket_message(page.messages[index].id)
                .expect("get message")
                .expect("message exists")
        };
        assert_eq!(
            load(1).payload,
            WebSocketPayload::Binary {
                base64: "AP8Q".to_owned()
            }
        );
        assert!(!load(1).is_truncated);
        assert_eq!(load(3).payload, WebSocketPayload::Text { text: long_text });
        assert!(load(3).is_truncated);

        assert_eq!(search_flow_ids(&storage, "needle"), vec![1]);
        assert_eq!(search_flow_ids(&storage, "alice"), vec![2, 1]);

        let finished_flow = storage
            .finish_websocket_flow(flow_key, 900)
            .expect("finish flow")
            .expect("flow exists");
        assert_eq!(finished_flow.total_ms, Some(900));
        let failed_flow = storage
            .set_websocket_flow_error(flow_key, "unreadable")
            .expect("set error")
            .expect("flow exists");
        assert_eq!(failed_flow.error.as_deref(), Some("unreadable"));
        let stored_flow = storage
            .get_flow_detail(FlowId(1))
            .expect("get flow")
            .expect("flow exists");
        assert_eq!(stored_flow.summary, failed_flow);
    }

    #[test]
    fn long_websocket_conversations_are_paged() {
        let storage = Storage::open_in_memory().expect("open storage");
        let flow = sample_flow(1);
        storage.insert_flow(&flow).expect("insert flow");
        let messages =
            vec![
                websocket_message(WebSocketSender::Client, WebSocketMessageKind::Text, b"tick");
                WEBSOCKET_PAGE_SIZE + 5
            ];
        storage
            .append_websocket_messages(WebSocketFlowKey::from(&flow.summary), &messages)
            .expect("append messages");

        let first_page = storage
            .list_websocket_messages(FlowId(1), None)
            .expect("first page");
        assert!(first_page.has_more);
        assert_eq!(first_page.messages.len(), WEBSOCKET_PAGE_SIZE);
        let last_id = first_page.messages.last().map(|message| message.id);
        let second_page = storage
            .list_websocket_messages(FlowId(1), last_id)
            .expect("second page");
        assert!(!second_page.has_more);
        assert_eq!(second_page.messages.len(), 5);
    }

    #[test]
    fn deleting_a_flow_removes_its_websocket_messages_and_stops_recording() {
        let storage = Storage::open_in_memory().expect("open storage");
        let message = websocket_message(
            WebSocketSender::Client,
            WebSocketMessageKind::Text,
            b"needle",
        );
        for flow_id in [1, 2, 3] {
            let flow = sample_flow(flow_id);
            storage.insert_flow(&flow).expect("insert flow");
            storage
                .append_websocket_messages(
                    WebSocketFlowKey::from(&flow.summary),
                    std::slice::from_ref(&message),
                )
                .expect("append message");
        }

        assert!(storage.delete_flow(FlowId(2)).expect("delete flow"));
        assert_eq!(count_searchable_messages(&storage), 2);
        assert_eq!(search_flow_ids(&storage, "needle"), vec![3, 1]);
        let deleted_key = WebSocketFlowKey::from(&sample_flow(2).summary);
        assert!(storage
            .append_websocket_messages(deleted_key, std::slice::from_ref(&message))
            .expect("append to deleted flow")
            .is_none());

        let mut reused_id = WebSocketFlowKey::from(&sample_flow(1).summary);
        reused_id.started_at_ms += 1;
        assert!(storage
            .append_websocket_messages(reused_id, &[message])
            .expect("append to a different flow with the same id")
            .is_none());

        storage.clear_history().expect("clear history");
        assert_eq!(count_searchable_messages(&storage), 0);
        assert!(storage
            .list_websocket_messages(FlowId(1), None)
            .expect("list messages")
            .messages
            .is_empty());
    }

    #[test]
    fn sessions_carry_websocket_messages_and_older_sessions_still_import() {
        let session_path = temp_file_path("mandar-websocket-session", "mandar");
        let source = Storage::open_in_memory().expect("open source");
        let flow = sample_flow(1);
        source.insert_flow(&flow).expect("insert flow");
        source
            .append_websocket_messages(
                WebSocketFlowKey::from(&flow.summary),
                &[websocket_message(
                    WebSocketSender::Client,
                    WebSocketMessageKind::Text,
                    b"needle",
                )],
            )
            .expect("append message");
        source.export_session(&session_path).expect("export");

        let target = Storage::open_in_memory().expect("open target");
        target.import_session(&session_path).expect("import");
        assert_eq!(search_flow_ids(&target, "needle"), vec![1]);
        assert_eq!(
            target
                .list_websocket_messages(FlowId(1), None)
                .expect("imported messages"),
            source
                .list_websocket_messages(FlowId(1), None)
                .expect("source messages")
        );

        Connection::open(&session_path)
            .expect("open session")
            .execute_batch("DROP TABLE websocket_messages; DROP TABLE websocket_messages_fts;")
            .expect("make the session look like an older one");
        target.import_session(&session_path).expect("import older");
        assert_eq!(target.count_flows().expect("count flows"), 1);
        assert!(search_flow_ids(&target, "needle").is_empty());

        let _ = std::fs::remove_file(&session_path);
    }

    #[test]
    fn databases_without_original_start_lines_still_open_and_import() {
        let old_path = temp_file_path("mandar-old-flows", "db");
        let old_storage = Storage::open_file(&old_path).expect("create database");
        old_storage
            .insert_flow(&sample_flow(1))
            .expect("insert flow");
        old_storage
            .lock_connection()
            .expect("lock connection")
            .execute_batch("ALTER TABLE flow_bodies DROP COLUMN original_start_line_json")
            .expect("return to the old schema");

        let importing_storage = Storage::open_in_memory().expect("open storage");
        importing_storage
            .import_session(&old_path)
            .expect("import old session");
        drop(old_storage);
        let upgraded_storage = Storage::open_file(&old_path).expect("open old database");

        for storage in [&importing_storage, &upgraded_storage] {
            let old_flow = storage
                .get_flow_detail(FlowId(1))
                .expect("read old flow")
                .expect("old flow exists");
            assert_eq!(old_flow.original_start_line, None);

            let new_flow = sample_flow(2);
            storage.insert_flow(&new_flow).expect("insert new flow");
            assert_eq!(
                storage.get_flow_detail(FlowId(2)).expect("read new flow"),
                Some(new_flow)
            );
        }

        for path in unlock_file_paths(&old_path) {
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn import_session_rejects_database_missing_tables_without_losing_data() {
        let foreign_db_path = temp_file_path("mandar-foreign", "sqlite");
        {
            let foreign_connection =
                Connection::open(&foreign_db_path).expect("open foreign sqlite");
            foreign_connection
                .execute_batch("CREATE TABLE unrelated (id INTEGER PRIMARY KEY);")
                .expect("create foreign table");
        }

        let storage = Storage::open_in_memory().expect("open memory storage");
        storage.insert_flow(&sample_flow(1)).expect("insert flow");

        let error = storage
            .import_session(&foreign_db_path)
            .expect_err("foreign session rejected");
        assert!(matches!(error, ProxyError::Validation(_)));
        assert_eq!(storage.count_flows().expect("existing flow preserved"), 1);

        let _ = std::fs::remove_file(&foreign_db_path);
    }
}
