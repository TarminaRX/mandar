use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::Instant;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use tokio::sync::broadcast;
use url::Url;

use crate::codec::{decode_body, extract_content_encoding, update_content_length_and_encoding};
use crate::error::ProxyError;
use crate::intercept::InterceptQueue;
use crate::rules::{
    apply_rewrite_rules_to_traffic, evaluate_intercept_rules, evaluate_response_intercept_rules,
    extract_primary_mime_type, MatchContext, MutableHttpMessage, MAX_RULE_BODY_DECODE_BYTES,
};
use crate::storage::Storage;
use crate::types::{
    Direction, FlowBatchEvent, FlowDetail, FlowId, FlowMessageSnapshot, FlowSummary, HttpHeader,
    InterceptDecision, InterceptEvent, InterceptRule, OriginalStartLine, PendingIntercept,
    ProxyConfig, RewriteAction, RewriteRule, RuleId,
};

#[derive(Clone)]
pub struct FlowBatcher {
    pending: Arc<Mutex<PendingFlowBatch>>,
    sender: broadcast::Sender<FlowBatchEvent>,
}

#[derive(Default)]
struct PendingFlowBatch {
    flows: HashMap<FlowId, FlowSummary>,
    cleared: bool,
}

impl FlowBatcher {
    pub fn new(sender: broadcast::Sender<FlowBatchEvent>) -> Self {
        Self {
            pending: Arc::new(Mutex::new(PendingFlowBatch::default())),
            sender,
        }
    }

    pub fn push(&self, summary: FlowSummary) {
        let mut pending = self.lock_pending();
        pending.flows.insert(summary.id, summary);
    }

    pub fn mark_cleared(&self) {
        let mut pending = self.lock_pending();
        pending.flows.clear();
        pending.cleared = true;
    }

    pub fn flush(&self) {
        let event = {
            let mut pending = self.lock_pending();
            if !pending.cleared && pending.flows.is_empty() {
                return;
            }

            let mut flows: Vec<FlowSummary> = pending.flows.drain().map(|(_, flow)| flow).collect();
            flows.sort_by_key(|flow| flow.id.0);
            let cleared = pending.cleared;
            pending.cleared = false;
            FlowBatchEvent { flows, cleared }
        };

        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<FlowBatchEvent> {
        self.sender.subscribe()
    }

    fn lock_pending(&self) -> MutexGuard<'_, PendingFlowBatch> {
        match self.pending.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

#[derive(Clone)]
pub struct Pipeline {
    storage: Storage,
    intercept_queue: InterceptQueue,
    config: Arc<RwLock<ProxyConfig>>,
    next_flow_id: Arc<AtomicU64>,
    flow_batcher: FlowBatcher,
    intercept_sender: broadcast::Sender<InterceptEvent>,
}

pub struct FlowContext {
    pub flow_id: FlowId,
    pub started_at_ms: i64,
    pub started_instant: Instant,
    pub method: String,
    pub url: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub path: String,
    pub query: Option<String>,
    pub protocol: String,
    pub original_start_line: OriginalStartLine,
    pub request_original: FlowMessageSnapshot,
    pub request_modified: Option<FlowMessageSnapshot>,
    pub response_original: Option<FlowMessageSnapshot>,
    pub response_modified: Option<FlowMessageSnapshot>,
    /// `None` when intercept was off as the request came through.
    pub request_passes_intercept_rules: Option<bool>,
    pub matched_rule_ids: Vec<RuleId>,
    pub auto_modified: bool,
    pub manual_modified: bool,
    pub dropped: bool,
    pub status: Option<u16>,
    pub mime_type: Option<String>,
    pub response_bytes: usize,
    pub ttfb_ms: Option<u64>,
    pub error: Option<String>,
}

pub struct RequestOutcome {
    pub context: FlowContext,
    pub method: String,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    pub body: Vec<u8>,
    pub mock_response: Option<crate::types::MockResponse>,
    pub dropped: bool,
    pub force_response_intercept: bool,
}

pub struct ResponseOutcome {
    pub status: u16,
    pub headers: Vec<HttpHeader>,
    pub body: Vec<u8>,
    pub dropped: bool,
}

impl Pipeline {
    pub fn new(
        storage: Storage,
        intercept_queue: InterceptQueue,
        config: Arc<RwLock<ProxyConfig>>,
        next_flow_id: Arc<AtomicU64>,
        flow_batcher: FlowBatcher,
        intercept_sender: broadcast::Sender<InterceptEvent>,
    ) -> Self {
        Self {
            storage,
            intercept_queue,
            config,
            next_flow_id,
            flow_batcher,
            intercept_sender,
        }
    }

    pub fn read_config(&self) -> ProxyConfig {
        match self.config.read() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn write_config(&self, config: ProxyConfig) {
        match self.config.write() {
            Ok(mut guard) => *guard = config,
            Err(poisoned) => *poisoned.into_inner() = config,
        }
    }

    pub fn next_flow_id(&self) -> u64 {
        self.next_flow_id.fetch_add(1, Ordering::SeqCst)
    }

    pub(crate) fn skip_stored_flow_ids(&self, storage: &Storage) -> Result<(), ProxyError> {
        let first_free_id = storage.max_flow_id()?.saturating_add(1);
        self.next_flow_id.fetch_max(first_free_id, Ordering::SeqCst);
        Ok(())
    }

    pub fn storage(&self) -> Storage {
        self.storage.clone()
    }

    pub fn intercept_queue(&self) -> InterceptQueue {
        self.intercept_queue.clone()
    }

    pub fn mark_flows_cleared(&self) {
        self.flow_batcher.mark_cleared();
    }

    pub fn flush_flows(&self) {
        self.flow_batcher.flush();
    }

    pub fn subscribe_flows(&self) -> broadcast::Receiver<FlowBatchEvent> {
        self.flow_batcher.subscribe()
    }

    pub fn subscribe_intercepts(&self) -> broadcast::Receiver<InterceptEvent> {
        self.intercept_sender.subscribe()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn begin_request(
        &self,
        flow_id: FlowId,
        method: String,
        url: String,
        protocol: String,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
    ) -> Result<RequestOutcome, ProxyError> {
        let config = self.read_config();
        let max_capture_bytes = config.max_body_capture_bytes;
        let started_at_ms = current_time_ms();
        let started_instant = Instant::now();

        let original_method = method.clone();
        let original_url = url.clone();
        let original_headers = headers.clone();
        let original_body = body.clone();

        let request_original =
            capture_snapshot(&original_headers, &original_body, max_capture_bytes);

        let mut message = MutableHttpMessage::request(method, url, headers, body);

        let rewrite_rules = self.load_rewrite_rules().await?;
        let rewrite_outcome = apply_rewrite_rules_to_traffic(&rewrite_rules, &mut message)?;
        let auto_modified = rewrite_outcome.modified;
        let matched_rule_ids = rewrite_outcome.matched_rule_ids;
        let mock_response = rewrite_outcome.mock_response;
        let mut manual_modified = false;
        let mut dropped = false;
        let mut force_response_intercept = false;
        let mut request_passes_intercept_rules = None;

        if mock_response.is_none() && config.intercept_enabled {
            let intercept_rules = self.load_intercept_rules().await?;
            let match_context = build_message_match_context(&message)?;

            let passes_rules = evaluate_intercept_rules(&intercept_rules, &match_context);
            request_passes_intercept_rules = Some(passes_rules);
            if passes_rules {
                let pending_snapshot =
                    capture_snapshot(&message.headers, &message.body, max_capture_bytes);
                let pending = PendingIntercept::from_snapshot(
                    flow_id,
                    Direction::Request,
                    started_at_ms,
                    message.method.clone(),
                    message.url.clone(),
                    protocol.clone(),
                    None,
                    pending_snapshot,
                    message.body.len() > max_capture_bytes,
                );

                let decision = self.park_intercept(pending).await;
                let message_before_edit = message.clone();
                match decision {
                    InterceptDecision::ForwardOriginal => {}
                    InterceptDecision::ForwardModified {
                        method: edited_method,
                        url: edited_url,
                        status: _,
                        headers: edited_headers,
                        body_text,
                        body_base64,
                    } => {
                        apply_request_modifications(
                            &mut message,
                            edited_method,
                            edited_url,
                            edited_headers,
                            body_text,
                            body_base64,
                        )?;
                    }
                    InterceptDecision::ForwardAndInterceptResponse {
                        method: edited_method,
                        url: edited_url,
                        headers: edited_headers,
                        body_text,
                        body_base64,
                    } => {
                        apply_request_modifications(
                            &mut message,
                            edited_method,
                            edited_url,
                            edited_headers,
                            body_text,
                            body_base64,
                        )?;
                        force_response_intercept = true;
                    }
                    InterceptDecision::Drop => {
                        dropped = true;
                    }
                }
                manual_modified = message != message_before_edit;
            }
        }

        let request_actually_changed = message.method != original_method
            || message.url != original_url
            || message.headers != original_headers
            || message.body != original_body;

        let final_request_snapshot =
            capture_snapshot(&message.headers, &message.body, max_capture_bytes);
        let request_modified = if request_actually_changed || manual_modified {
            Some(final_request_snapshot)
        } else {
            None
        };

        let (scheme, host, port, path, query) = parse_url_parts(&message.url)?;
        let final_method = message.method;
        let final_url = message.url;
        let final_headers = message.headers;
        let final_body = message.body;

        let context = FlowContext {
            flow_id,
            started_at_ms,
            started_instant,
            method: final_method.clone(),
            url: final_url.clone(),
            scheme,
            host,
            port,
            path,
            query,
            protocol,
            original_start_line: OriginalStartLine {
                method: original_method,
                url: original_url,
                status: None,
            },
            request_original,
            request_modified,
            response_original: None,
            response_modified: None,
            request_passes_intercept_rules,
            matched_rule_ids,
            auto_modified,
            manual_modified,
            dropped: false,
            status: None,
            mime_type: None,
            response_bytes: 0,
            ttfb_ms: None,
            error: None,
        };

        Ok(RequestOutcome {
            context,
            method: final_method,
            url: final_url,
            headers: final_headers,
            body: final_body,
            mock_response,
            dropped,
            force_response_intercept,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn process_response(
        &self,
        context: &mut FlowContext,
        status: u16,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
        force_response_intercept: bool,
        ttfb_ms: u64,
    ) -> Result<ResponseOutcome, ProxyError> {
        let config = self.read_config();
        let max_capture_bytes = config.max_body_capture_bytes;
        context.ttfb_ms = Some(ttfb_ms);
        context.original_start_line.status = Some(status);

        let original_status = status;
        let original_headers = headers.clone();
        let original_body = body.clone();
        let response_original =
            capture_snapshot(&original_headers, &original_body, max_capture_bytes);

        let mut message = MutableHttpMessage::response(
            context.method.clone(),
            context.url.clone(),
            status,
            headers,
            body,
        );

        let rewrite_rules = self.load_rewrite_rules().await?;
        let rewrite_outcome = apply_rewrite_rules_to_traffic(&rewrite_rules, &mut message)?;

        let auto_modified = context.auto_modified || rewrite_outcome.modified;
        let mut matched_rule_ids = context.matched_rule_ids.clone();
        matched_rule_ids.extend(rewrite_outcome.matched_rule_ids);
        let mut response_manually_modified = false;

        let intercept_rules = if force_response_intercept || !config.intercept_enabled {
            None
        } else {
            Some(self.load_intercept_rules().await?)
        };

        let should_intercept_response = if force_response_intercept {
            true
        } else if let Some(rules) = intercept_rules.as_deref() {
            let match_context = build_message_match_context(&message)?;
            let request_passes_rules = match context.request_passes_intercept_rules {
                Some(passes_rules) => passes_rules,
                None => evaluate_intercept_rules(rules, &build_request_match_context(context)?),
            };
            evaluate_response_intercept_rules(rules, &match_context, request_passes_rules)
        } else {
            false
        };

        let mut dropped = false;
        if should_intercept_response {
            let pending_snapshot =
                capture_snapshot(&message.headers, &message.body, max_capture_bytes);
            let pending = PendingIntercept::from_snapshot(
                context.flow_id,
                Direction::Response,
                current_time_ms(),
                context.method.clone(),
                context.url.clone(),
                context.protocol.clone(),
                message.status,
                pending_snapshot,
                message.body.len() > max_capture_bytes,
            );

            let decision = self.park_intercept(pending).await;
            let message_before_edit = message.clone();
            match decision {
                InterceptDecision::ForwardOriginal => {}
                InterceptDecision::ForwardModified {
                    method: _,
                    url: _,
                    status: edited_status,
                    headers: edited_headers,
                    body_text,
                    body_base64,
                } => {
                    apply_response_modifications(
                        &mut message,
                        edited_status,
                        edited_headers,
                        body_text,
                        body_base64,
                    )?;
                }
                InterceptDecision::ForwardAndInterceptResponse {
                    method: _,
                    url: _,
                    headers: edited_headers,
                    body_text,
                    body_base64,
                } => {
                    apply_response_modifications(
                        &mut message,
                        None,
                        edited_headers,
                        body_text,
                        body_base64,
                    )?;
                }
                InterceptDecision::Drop => {
                    dropped = true;
                }
            }
            response_manually_modified = message != message_before_edit;
        }
        let manual_modified = context.manual_modified || response_manually_modified;

        if dropped {
            context.dropped = true;
            context.status = None;
            context.mime_type = None;
            context.response_bytes = 0;
            context.response_original = Some(response_original);
            context.response_modified = None;
            context.auto_modified = auto_modified;
            context.manual_modified = manual_modified;
            context.matched_rule_ids = matched_rule_ids;
            return Ok(ResponseOutcome {
                status: 502,
                headers: Vec::new(),
                body: Vec::new(),
                dropped: true,
            });
        }

        let final_status = message.status.unwrap_or(original_status);
        let final_headers = message.headers;
        let final_body = message.body;
        let response_actually_changed = final_status != original_status
            || final_headers != original_headers
            || final_body != original_body;

        let final_snapshot = capture_snapshot(&final_headers, &final_body, max_capture_bytes);
        let response_modified = if response_actually_changed || response_manually_modified {
            Some(final_snapshot.clone())
        } else {
            None
        };

        context.response_original = Some(response_original);
        context.response_modified = response_modified;
        context.status = Some(final_status);
        context.mime_type = extract_primary_mime_type(&final_headers);
        context.response_bytes = final_snapshot.size_bytes;
        context.auto_modified = auto_modified;
        context.manual_modified = manual_modified;
        context.matched_rule_ids = matched_rule_ids;

        Ok(ResponseOutcome {
            status: final_status,
            headers: final_headers,
            body: final_body,
            dropped: false,
        })
    }

    /// A live response starts before its body is known, so only its status and headers can change.
    pub(crate) async fn begin_live_response(
        &self,
        context: &mut FlowContext,
        status: u16,
        headers: Vec<HttpHeader>,
        ttfb_ms: u64,
    ) -> Result<(u16, Vec<HttpHeader>), ProxyError> {
        context.ttfb_ms = Some(ttfb_ms);
        context.original_start_line.status = Some(status);
        context.response_original = Some(FlowMessageSnapshot::from_parts(headers.clone(), &[]));

        let mut message = MutableHttpMessage::response(
            context.method.clone(),
            context.url.clone(),
            status,
            headers,
            Vec::new(),
        );
        let mut rewrite_rules = self.load_rewrite_rules().await?;
        for rule in &mut rewrite_rules {
            rule.actions.retain(|action| !rewrites_body(action));
        }
        let rewrite_outcome = apply_rewrite_rules_to_traffic(&rewrite_rules, &mut message)?;

        let final_status = message.status.unwrap_or(status);
        if rewrite_outcome.modified {
            context.auto_modified = true;
            context.response_modified = Some(FlowMessageSnapshot::from_parts(
                message.headers.clone(),
                &[],
            ));
        }
        context
            .matched_rule_ids
            .extend(rewrite_outcome.matched_rule_ids);
        context.status = Some(final_status);
        context.mime_type = extract_primary_mime_type(&message.headers);
        Ok((final_status, message.headers))
    }

    pub(crate) async fn open_live_flow(
        &self,
        context: FlowContext,
    ) -> Result<FlowDetail, ProxyError> {
        self.store_flow_detail(context, None).await
    }

    pub async fn complete_mock_flow(
        &self,
        mut context: FlowContext,
        status: u16,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
        total_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        let max_capture_bytes = self.read_config().max_body_capture_bytes;
        let response_snapshot = capture_snapshot(&headers, &body, max_capture_bytes);

        context.status = Some(status);
        context.mime_type = extract_primary_mime_type(&headers);
        context.response_bytes = response_snapshot.size_bytes;
        context.response_original = Some(response_snapshot);
        context.response_modified = None;
        context.ttfb_ms = Some(0);
        context.dropped = false;

        self.finish_flow(context, total_ms).await
    }

    pub async fn complete_dropped_request_flow(
        &self,
        mut context: FlowContext,
        total_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        context.dropped = true;
        context.status = None;
        context.mime_type = None;
        context.response_bytes = 0;
        context.response_original = None;
        context.response_modified = None;
        context.ttfb_ms = None;

        self.finish_flow(context, total_ms).await
    }

    pub async fn complete_error_flow(
        &self,
        mut context: FlowContext,
        status: u16,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
        error_message: String,
        total_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        let max_capture_bytes = self.read_config().max_body_capture_bytes;
        let response_snapshot = capture_snapshot(&headers, &body, max_capture_bytes);

        context.status = Some(status);
        context.mime_type = extract_primary_mime_type(&headers);
        context.response_bytes = response_snapshot.size_bytes;
        context.response_original = Some(response_snapshot);
        context.response_modified = None;
        context.ttfb_ms = None;
        context.error = Some(error_message);
        context.dropped = false;

        self.finish_flow(context, total_ms).await
    }

    /// WebSocket handshakes skip rules and intercept, so they do not go through `begin_request`.
    pub(crate) fn begin_websocket_flow(
        &self,
        handshake_url: &str,
        protocol: String,
        headers: &[HttpHeader],
    ) -> Result<FlowContext, ProxyError> {
        let url = websocket_url(handshake_url);
        let (scheme, host, port, path, query) = parse_url_parts(&url)?;

        Ok(FlowContext {
            flow_id: FlowId(self.next_flow_id()),
            started_at_ms: current_time_ms(),
            started_instant: Instant::now(),
            method: "GET".to_owned(),
            original_start_line: OriginalStartLine {
                method: "GET".to_owned(),
                url: url.clone(),
                status: None,
            },
            url,
            scheme,
            host,
            port,
            path,
            query,
            protocol,
            request_original: FlowMessageSnapshot::from_parts(headers.to_vec(), &[]),
            request_modified: None,
            response_original: None,
            response_modified: None,
            request_passes_intercept_rules: None,
            matched_rule_ids: Vec::new(),
            auto_modified: false,
            manual_modified: false,
            dropped: false,
            status: None,
            mime_type: None,
            response_bytes: 0,
            ttfb_ms: None,
            error: None,
        })
    }

    pub(crate) async fn complete_refused_websocket_flow(
        &self,
        context: FlowContext,
        status: u16,
        headers: &[HttpHeader],
        body: &[u8],
        total_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        let context = self.with_websocket_response(context, status, headers, body, total_ms);
        self.finish_flow(context, total_ms).await
    }

    pub(crate) async fn open_websocket_flow(
        &self,
        context: FlowContext,
        status: u16,
        headers: &[HttpHeader],
        ttfb_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        let context = self.with_websocket_response(context, status, headers, &[], ttfb_ms);
        self.store_flow(context, None).await
    }

    fn with_websocket_response(
        &self,
        mut context: FlowContext,
        status: u16,
        headers: &[HttpHeader],
        body: &[u8],
        ttfb_ms: u64,
    ) -> FlowContext {
        let max_capture_bytes = self.read_config().max_body_capture_bytes;
        let response_snapshot = capture_snapshot(headers, body, max_capture_bytes);

        context.status = Some(status);
        context.original_start_line.status = Some(status);
        context.mime_type = extract_primary_mime_type(headers);
        context.response_bytes = response_snapshot.size_bytes;
        context.response_original = Some(response_snapshot);
        context.ttfb_ms = Some(ttfb_ms);
        context
    }

    pub(crate) fn publish_flow(&self, summary: FlowSummary) {
        self.flow_batcher.push(summary);
    }

    pub async fn finish_flow(
        &self,
        context: FlowContext,
        total_ms: u64,
    ) -> Result<FlowSummary, ProxyError> {
        self.store_flow(context, Some(total_ms)).await
    }

    async fn store_flow(
        &self,
        context: FlowContext,
        total_ms: Option<u64>,
    ) -> Result<FlowSummary, ProxyError> {
        let detail = self.store_flow_detail(context, total_ms).await?;
        Ok(detail.summary)
    }

    async fn store_flow_detail(
        &self,
        context: FlowContext,
        total_ms: Option<u64>,
    ) -> Result<FlowDetail, ProxyError> {
        let summary = FlowSummary {
            id: context.flow_id,
            started_at_ms: context.started_at_ms,
            method: context.method,
            scheme: context.scheme,
            host: context.host,
            port: context.port,
            path: context.path,
            query: context.query,
            protocol: context.protocol,
            status: context.status,
            mime_type: context.mime_type,
            request_bytes: context.request_original.size_bytes,
            response_bytes: context.response_bytes,
            ttfb_ms: context.ttfb_ms,
            total_ms,
            auto_modified: context.auto_modified,
            manual_modified: context.manual_modified,
            dropped: context.dropped,
            error: context.error,
        };

        let mut detail = FlowDetail {
            summary,
            original_start_line: Some(context.original_start_line),
            request_original: context.request_original,
            request_modified: context.request_modified,
            response_original: context.response_original,
            response_modified: context.response_modified,
            matched_rule_ids: context.matched_rule_ids,
        };

        let pipeline = self.clone();
        let detail = run_storage_blocking(self.storage(), move |storage| {
            // A session imported while this request was underway may have taken its id.
            while !storage.insert_flow_if_id_is_free(&detail)? {
                pipeline.skip_stored_flow_ids(&storage)?;
                detail.summary.id = FlowId(pipeline.next_flow_id());
            }
            Ok(detail)
        })
        .await?;
        self.flow_batcher.push(detail.summary.clone());

        Ok(detail)
    }

    async fn park_intercept(&self, pending: PendingIntercept) -> InterceptDecision {
        let flow_id = pending.flow_id;
        let direction = pending.direction;
        let receiver = self.intercept_queue.enqueue(pending.clone());

        // Switching intercept or the proxy off empties the queue once, and this message may have just missed it.
        if self.intercept_queue.is_closed() || !self.read_config().intercept_enabled {
            self.intercept_queue.discard(flow_id);
            return InterceptDecision::ForwardOriginal;
        }

        let _ = self
            .intercept_sender
            .send(InterceptEvent::Queued { intercept: pending });
        let _paused_message = PausedMessage {
            pipeline: self,
            flow_id,
            direction,
        };

        match receiver.await {
            Ok(decision) => decision,
            Err(_) => InterceptDecision::ForwardOriginal,
        }
    }

    async fn load_rewrite_rules(&self) -> Result<Vec<RewriteRule>, ProxyError> {
        let storage = self.storage.clone();
        run_storage_blocking(storage, |storage| storage.list_rewrite_rules()).await
    }

    async fn load_intercept_rules(&self) -> Result<Vec<InterceptRule>, ProxyError> {
        let storage = self.storage.clone();
        run_storage_blocking(storage, |storage| storage.list_intercept_rules()).await
    }
}

/// Announces the end of a pause on drop, which also covers a client that hangs up while waiting.
struct PausedMessage<'a> {
    pipeline: &'a Pipeline,
    flow_id: FlowId,
    direction: Direction,
}

impl Drop for PausedMessage<'_> {
    fn drop(&mut self) {
        self.pipeline.intercept_queue.discard(self.flow_id);
        let _ = self
            .pipeline
            .intercept_sender
            .send(InterceptEvent::Resolved {
                flow_id: self.flow_id,
                direction: self.direction,
            });
    }
}

pub(crate) async fn run_storage_blocking<T, F>(
    storage: Storage,
    operation: F,
) -> Result<T, ProxyError>
where
    T: Send + 'static,
    F: FnOnce(Storage) -> Result<T, ProxyError> + Send + 'static,
{
    tokio::task::spawn_blocking(move || operation(storage))
        .await
        .map_err(|error| ProxyError::Storage(format!("blocking storage task failed: {error}")))?
}

pub(crate) fn current_time_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn capture_snapshot(
    headers: &[HttpHeader],
    body: &[u8],
    max_body_capture_bytes: usize,
) -> FlowMessageSnapshot {
    let captured_length = body.len().min(max_body_capture_bytes);
    FlowMessageSnapshot::from_parts(headers.to_vec(), &body[..captured_length])
}

fn decoded_body_text(headers: &[HttpHeader], body: &[u8]) -> Option<String> {
    if body.is_empty() {
        return None;
    }

    let encoding = extract_content_encoding(headers);
    let decoded = decode_body(encoding, body, MAX_RULE_BODY_DECODE_BYTES).ok()?;

    if crate::types::is_binary_body(&decoded) {
        return None;
    }

    String::from_utf8(decoded).ok()
}

fn build_message_match_context(message: &MutableHttpMessage) -> Result<MatchContext, ProxyError> {
    let body_text = decoded_body_text(&message.headers, &message.body);

    MatchContext::from_url(
        message.direction,
        &message.method,
        &message.url,
        message.status,
        &message.headers,
        body_text.as_deref(),
    )
}

/// Only for requests that intercept never saw, which nobody can have edited by hand.
fn build_request_match_context(context: &FlowContext) -> Result<MatchContext, ProxyError> {
    let request = context
        .request_modified
        .as_ref()
        .unwrap_or(&context.request_original);
    MatchContext::from_url(
        Direction::Request,
        &context.method,
        &context.url,
        None,
        &request.headers,
        request.body_text.as_deref(),
    )
}

fn rewrites_body(action: &RewriteAction) -> bool {
    matches!(
        action,
        RewriteAction::ReplaceBody { .. } | RewriteAction::PatchJson { .. }
    )
}

fn websocket_url(handshake_url: &str) -> String {
    match handshake_url.strip_prefix("http") {
        Some(rest) => format!("ws{rest}"),
        None => handshake_url.to_owned(),
    }
}

fn parse_url_parts(url: &str) -> Result<(String, String, u16, String, Option<String>), ProxyError> {
    let parsed_url = Url::parse(url)
        .map_err(|error| ProxyError::Validation(format!("invalid request URL '{url}': {error}")))?;

    let scheme = parsed_url.scheme().to_owned();
    let host = parsed_url.host_str().map(str::to_owned).unwrap_or_default();
    let port = parsed_url.port_or_known_default().unwrap_or(80);
    let path = if parsed_url.path().is_empty() {
        "/".to_owned()
    } else {
        parsed_url.path().to_owned()
    };
    let query = parsed_url.query().map(str::to_owned);

    Ok((scheme, host, port, path, query))
}

fn apply_edited_body(
    message: &mut MutableHttpMessage,
    body_text: Option<String>,
    body_base64: Option<String>,
) -> Result<(), ProxyError> {
    if body_text.is_none() && body_base64.is_none() {
        return Ok(());
    }

    // Edited text is already decompressed, while base64 carries the original, still encoded bytes.
    let content_encoding = if body_text.is_some() {
        None
    } else {
        extract_content_encoding(&message.headers).map(str::to_owned)
    };

    if let Some(text) = body_text {
        message.body = text.into_bytes();
    } else if let Some(encoded_body) = body_base64 {
        message.body = BASE64_STANDARD
            .decode(encoded_body.as_bytes())
            .map_err(|error| {
                ProxyError::Validation(format!("invalid edited body base64: {error}"))
            })?;
    }

    update_content_length_and_encoding(
        &mut message.headers,
        message.body.len(),
        content_encoding.as_deref(),
    );

    Ok(())
}

fn apply_request_modifications(
    message: &mut MutableHttpMessage,
    method: Option<String>,
    url: Option<String>,
    headers: Vec<HttpHeader>,
    body_text: Option<String>,
    body_base64: Option<String>,
) -> Result<(), ProxyError> {
    if let Some(edited_method) = method {
        let trimmed_method = edited_method.trim();
        if !trimmed_method.is_empty() {
            message.method = trimmed_method.to_owned();
        }
    }

    if let Some(edited_url) = url {
        let trimmed_url = edited_url.trim();
        if !trimmed_url.is_empty() {
            Url::parse(trimmed_url).map_err(|error| {
                ProxyError::Validation(format!("invalid edited URL '{trimmed_url}': {error}"))
            })?;
            message.url = trimmed_url.to_owned();
        }
    }

    message.headers = headers;

    apply_edited_body(message, body_text, body_base64)
}

fn apply_response_modifications(
    message: &mut MutableHttpMessage,
    status: Option<u16>,
    headers: Vec<HttpHeader>,
    body_text: Option<String>,
    body_base64: Option<String>,
) -> Result<(), ProxyError> {
    if let Some(edited_status) = status {
        message.status = Some(edited_status);
    }

    message.headers = headers;

    apply_edited_body(message, body_text, body_base64)
}
