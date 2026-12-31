use std::fmt;

use regex::RegexBuilder;
use serde_json::Value;
use url::Url;

use crate::codec::{
    decode_body, encode_body, extract_content_encoding, update_content_length_and_encoding,
};
use crate::error::ProxyError;
use crate::rules::matcher::{
    compile_condition_list, evaluate_compiled_conditions, validate_condition, MatchContext,
};
use crate::types::{
    is_binary_body, Direction, HttpHeader, JsonPatchOp, MockResponse, RewriteAction, RewriteRule,
    RuleId,
};

pub const MAX_RULE_BODY_DECODE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutableHttpMessage {
    pub direction: Direction,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub headers: Vec<HttpHeader>,
    pub body: Vec<u8>,
    pub mock_response: Option<MockResponse>,
}

impl MutableHttpMessage {
    pub fn request(
        method: impl Into<String>,
        url: impl Into<String>,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            direction: Direction::Request,
            method: method.into(),
            url: url.into(),
            status: None,
            headers,
            body,
            mock_response: None,
        }
    }

    pub fn response(
        method: impl Into<String>,
        url: impl Into<String>,
        status: u16,
        headers: Vec<HttpHeader>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            direction: Direction::Response,
            method: method.into(),
            url: url.into(),
            status: Some(status),
            headers,
            body,
            mock_response: None,
        }
    }

    pub fn body_text(&self) -> Option<String> {
        if is_binary_body(&self.body) {
            return None;
        }

        std::str::from_utf8(&self.body).ok().map(str::to_owned)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case(name))
            .map(|header| header.value.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RewriteOutcome {
    pub matched_rule_ids: Vec<RuleId>,
    pub modified: bool,
    pub mock_response: Option<MockResponse>,
}

#[derive(Clone, Copy)]
enum RuleFailurePolicy {
    Report,
    Skip,
}

impl RuleFailurePolicy {
    fn handle(self, rule: &RewriteRule, error: ProxyError) -> Result<(), ProxyError> {
        match self {
            Self::Report => Err(error),
            Self::Skip => {
                tracing::warn!(rule_id = %rule.id, error = %error, "skipping rewrite rule step");
                Ok(())
            }
        }
    }
}

/// Stops at the first action that cannot be applied, so the rule tester can explain it.
pub fn apply_rewrite_rules(
    rules: &[RewriteRule],
    message: &mut MutableHttpMessage,
) -> Result<RewriteOutcome, ProxyError> {
    run_rewrite_rules(rules, message, RuleFailurePolicy::Report)
}

/// Skips actions that cannot be applied, because an image must still load under a text rule.
pub fn apply_rewrite_rules_to_traffic(
    rules: &[RewriteRule],
    message: &mut MutableHttpMessage,
) -> Result<RewriteOutcome, ProxyError> {
    run_rewrite_rules(rules, message, RuleFailurePolicy::Skip)
}

fn rule_matches(rule: &RewriteRule, message: &MutableHttpMessage) -> Result<bool, ProxyError> {
    let context = build_match_context(message)?;
    let compiled_conditions = compile_condition_list(&rule.conditions)?;
    Ok(evaluate_compiled_conditions(
        rule.combinator,
        &compiled_conditions,
        &context,
    ))
}

fn run_rewrite_rules(
    rules: &[RewriteRule],
    message: &mut MutableHttpMessage,
    failure_policy: RuleFailurePolicy,
) -> Result<RewriteOutcome, ProxyError> {
    let mut directional_rules: Vec<&RewriteRule> = rules
        .iter()
        .filter(|rule| rule.enabled && rule.direction == message.direction)
        .collect();
    directional_rules.sort_by_key(|rule| rule.sort_order);

    let mut outcome = RewriteOutcome::default();

    for rule in directional_rules {
        match rule_matches(rule, message) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(error) => {
                failure_policy.handle(rule, error)?;
                continue;
            }
        }

        outcome.matched_rule_ids.push(rule.id.clone());

        for action in &rule.actions {
            match apply_rewrite_action(action, message) {
                Ok(true) => outcome.modified = true,
                Ok(false) => {}
                Err(error) => failure_policy.handle(rule, error)?,
            }

            if let Some(mock_response) = &message.mock_response {
                outcome.mock_response = Some(mock_response.clone());
                outcome.modified = true;
                return Ok(outcome);
            }
        }

        if rule.stop_on_match {
            break;
        }
    }

    Ok(outcome)
}

fn build_match_context(message: &MutableHttpMessage) -> Result<MatchContext, ProxyError> {
    let parsed_url = parse_message_url(message)?;
    let host = parsed_url.host_str().unwrap_or_default();
    let query = parsed_url.query().filter(|value| !value.is_empty());
    let body_text = decode_body_for_matching(message);

    Ok(MatchContext::from_parts(
        message.direction,
        &message.method,
        host,
        parsed_url.path(),
        query,
        message.status,
        &message.headers,
        body_text.as_deref(),
    ))
}

fn decode_body_for_matching(message: &MutableHttpMessage) -> Option<String> {
    if message.body.is_empty() {
        return None;
    }

    let encoding = extract_content_encoding(&message.headers);
    let decoded = match decode_body(encoding, &message.body, MAX_RULE_BODY_DECODE_BYTES) {
        Ok(value) => value,
        Err(error) => {
            tracing::debug!(
                error = %error,
                "could not decode message body for rule condition matching"
            );
            return None;
        }
    };

    if is_binary_body(&decoded) {
        return None;
    }

    String::from_utf8(decoded).ok()
}

fn apply_rewrite_action(
    action: &RewriteAction,
    message: &mut MutableHttpMessage,
) -> Result<bool, ProxyError> {
    match action {
        RewriteAction::SetHeader { name, value } => {
            Ok(set_header(&mut message.headers, name, value))
        }
        RewriteAction::AddHeader { name, value } => {
            message.headers.push(HttpHeader {
                name: name.clone(),
                value: value.clone(),
            });
            Ok(true)
        }
        RewriteAction::RemoveHeader { name } => Ok(remove_header(&mut message.headers, name)),
        RewriteAction::ReplaceInHeader {
            name,
            pattern,
            replacement,
            is_regex,
        } => replace_in_header(&mut message.headers, name, pattern, replacement, *is_regex),
        RewriteAction::RewritePath {
            pattern,
            replacement,
            is_regex,
        } => rewrite_path(message, pattern, replacement, *is_regex),
        RewriteAction::SetQueryParam { key, value } => set_query_param(message, key, value),
        RewriteAction::RemoveQueryParam { key } => remove_query_param(message, key),
        RewriteAction::ReplaceBody {
            pattern,
            replacement,
            is_regex,
        } => replace_body(message, pattern, replacement, *is_regex),
        RewriteAction::PatchJson {
            pointer,
            op,
            value_json,
        } => patch_json(message, pointer, *op, value_json.as_deref()),
        RewriteAction::SetStatus { code } => set_status(message, *code),
        RewriteAction::MockResponse {
            status,
            headers,
            body,
        } => apply_mock_response(message, *status, headers, body),
    }
}

fn set_header(headers: &mut Vec<HttpHeader>, name: &str, value: &str) -> bool {
    let replacement = HttpHeader {
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let existing_headers = std::mem::take(headers);
    let mut changed = false;
    let mut inserted_first = false;

    for header in existing_headers {
        if header.name.eq_ignore_ascii_case(name) {
            if !inserted_first {
                if header != replacement {
                    changed = true;
                }
                headers.push(replacement.clone());
                inserted_first = true;
            } else {
                changed = true;
            }
        } else {
            headers.push(header);
        }
    }

    if !inserted_first {
        headers.push(replacement);
        changed = true;
    }

    changed
}

fn remove_header(headers: &mut Vec<HttpHeader>, name: &str) -> bool {
    let original_count = headers.len();
    headers.retain(|header| !header.name.eq_ignore_ascii_case(name));
    headers.len() != original_count
}

fn replace_in_header(
    headers: &mut [HttpHeader],
    name: &str,
    pattern: &str,
    replacement: &str,
    is_regex: bool,
) -> Result<bool, ProxyError> {
    let regex = if is_regex {
        Some(compile_regex(pattern)?)
    } else {
        None
    };

    let mut changed = false;
    for header in headers.iter_mut() {
        if !header.name.eq_ignore_ascii_case(name) {
            continue;
        }

        let replaced = match &regex {
            Some(regex) => regex.replace_all(&header.value, replacement).into_owned(),
            None => header.value.replace(pattern, replacement),
        };

        if replaced != header.value {
            header.value = replaced;
            changed = true;
        }
    }

    Ok(changed)
}

fn parse_message_url(message: &MutableHttpMessage) -> Result<Url, ProxyError> {
    Url::parse(&message.url).map_err(|error| {
        ProxyError::Validation(format!("invalid message URL '{}': {error}", message.url))
    })
}

fn rewrite_path(
    message: &mut MutableHttpMessage,
    pattern: &str,
    replacement: &str,
    is_regex: bool,
) -> Result<bool, ProxyError> {
    let mut parsed_url = parse_message_url(message)?;
    let current_path = parsed_url.path().to_owned();

    let new_path = if is_regex {
        let regex = compile_regex(pattern)?;
        regex.replace_all(&current_path, replacement).into_owned()
    } else {
        current_path.replace(pattern, replacement)
    };

    if new_path == current_path {
        return Ok(false);
    }

    parsed_url.set_path(&new_path);
    let new_url = parsed_url.to_string();
    if new_url == message.url {
        return Ok(false);
    }

    message.url = new_url;
    Ok(true)
}

fn set_query_param(
    message: &mut MutableHttpMessage,
    key: &str,
    value: &str,
) -> Result<bool, ProxyError> {
    let mut parsed_url = parse_message_url(message)?;
    let existing_pairs: Vec<(String, String)> = parsed_url
        .query_pairs()
        .map(|(pair_key, pair_value)| (pair_key.into_owned(), pair_value.into_owned()))
        .collect();

    let mut updated_pairs = Vec::with_capacity(existing_pairs.len() + 1);
    let mut replaced = false;

    for (pair_key, pair_value) in existing_pairs {
        if pair_key == key {
            if !replaced {
                updated_pairs.push((key.to_owned(), value.to_owned()));
                replaced = true;
            }
        } else {
            updated_pairs.push((pair_key, pair_value));
        }
    }

    if !replaced {
        updated_pairs.push((key.to_owned(), value.to_owned()));
    }

    parsed_url
        .query_pairs_mut()
        .clear()
        .extend_pairs(updated_pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    let new_url = parsed_url.to_string();

    if new_url == message.url {
        return Ok(false);
    }

    message.url = new_url;
    Ok(true)
}

fn remove_query_param(message: &mut MutableHttpMessage, key: &str) -> Result<bool, ProxyError> {
    let mut parsed_url = parse_message_url(message)?;
    let existing_pairs: Vec<(String, String)> = parsed_url
        .query_pairs()
        .map(|(pair_key, pair_value)| (pair_key.into_owned(), pair_value.into_owned()))
        .collect();

    let original_count = existing_pairs.len();
    let remaining_pairs: Vec<(String, String)> = existing_pairs
        .into_iter()
        .filter(|(pair_key, _)| pair_key != key)
        .collect();

    if remaining_pairs.len() == original_count {
        return Ok(false);
    }

    if remaining_pairs.is_empty() {
        parsed_url.set_query(None);
    } else {
        parsed_url.query_pairs_mut().clear().extend_pairs(
            remaining_pairs
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str())),
        );
    }

    let new_url = parsed_url.to_string();
    if new_url == message.url {
        return Ok(false);
    }

    message.url = new_url;
    Ok(true)
}

fn decode_text_body(message: &MutableHttpMessage) -> Result<(String, Option<String>), ProxyError> {
    let encoding = extract_content_encoding(&message.headers).map(str::to_owned);
    let decoded = decode_body(
        encoding.as_deref(),
        &message.body,
        MAX_RULE_BODY_DECODE_BYTES,
    )?;

    let text = String::from_utf8(decoded)
        .map_err(|_| ProxyError::Codec("body is not valid UTF-8".to_owned()))?;
    if text.contains('\0') {
        return Err(ProxyError::Codec(
            "cannot apply text body rewrite to binary body".to_owned(),
        ));
    }

    Ok((text, encoding))
}

fn write_text_body(
    message: &mut MutableHttpMessage,
    new_text: String,
    encoding: Option<&str>,
) -> Result<(), ProxyError> {
    let new_body = match encoding {
        Some(encoding_value) => encode_body(Some(encoding_value), new_text.as_bytes())?,
        None => new_text.into_bytes(),
    };

    message.body = new_body;
    update_content_length_and_encoding(&mut message.headers, message.body.len(), encoding);
    Ok(())
}

fn replace_body(
    message: &mut MutableHttpMessage,
    pattern: &str,
    replacement: &str,
    is_regex: bool,
) -> Result<bool, ProxyError> {
    let (text, encoding) = decode_text_body(message)?;

    let new_text = if is_regex {
        let regex = compile_regex(pattern)?;
        regex.replace_all(&text, replacement).into_owned()
    } else {
        text.replace(pattern, replacement)
    };

    if new_text == text {
        return Ok(false);
    }

    write_text_body(message, new_text, encoding.as_deref())?;
    Ok(true)
}

fn patch_json(
    message: &mut MutableHttpMessage,
    pointer_text: &str,
    op: JsonPatchOp,
    value_json: Option<&str>,
) -> Result<bool, ProxyError> {
    let pointer = JsonPointer::parse(pointer_text)?;
    let (text, encoding) = decode_text_body(message)?;
    let parsed_value: Value = serde_json::from_str(&text)
        .map_err(|error| ProxyError::Validation(format!("body is not valid JSON: {error}")))?;
    let mut mutated_value = parsed_value.clone();

    match op {
        JsonPatchOp::Set => {
            let value_json = value_json.ok_or_else(|| {
                ProxyError::InvalidRule("PatchJson Set action requires valueJson".to_owned())
            })?;
            let new_value: Value = serde_json::from_str(value_json).map_err(|error| {
                ProxyError::Validation(format!("invalid JSON value in PatchJson action: {error}"))
            })?;
            set_json_pointer(&mut mutated_value, &pointer, new_value)?;
        }
        JsonPatchOp::Remove => {
            remove_json_pointer(&mut mutated_value, &pointer)?;
        }
    }

    if mutated_value == parsed_value {
        return Ok(false);
    }

    let serialized = serde_json::to_string(&mutated_value).map_err(|error| {
        ProxyError::Validation(format!("failed to serialize JSON body: {error}"))
    })?;
    write_text_body(message, serialized, encoding.as_deref())?;
    Ok(true)
}

fn set_status(message: &mut MutableHttpMessage, code: u16) -> Result<bool, ProxyError> {
    if message.direction != Direction::Response {
        return Err(ProxyError::InvalidRule(
            "SetStatus action is only valid for response messages".to_owned(),
        ));
    }

    validate_status_code(code)?;

    let changed = message.status != Some(code);
    message.status = Some(code);
    Ok(changed)
}

fn apply_mock_response(
    message: &mut MutableHttpMessage,
    status: u16,
    headers: &[HttpHeader],
    body: &str,
) -> Result<bool, ProxyError> {
    if message.direction != Direction::Request {
        return Err(ProxyError::InvalidRule(
            "MockResponse action is only valid for request messages".to_owned(),
        ));
    }

    validate_status_code(status)?;

    message.mock_response = Some(MockResponse {
        status,
        headers: headers.to_vec(),
        body: body.to_owned(),
    });
    Ok(true)
}

fn compile_regex(pattern: &str) -> Result<regex::Regex, ProxyError> {
    RegexBuilder::new(pattern)
        .build()
        .map_err(|error| ProxyError::InvalidRegex(format!("invalid regex '{pattern}': {error}")))
}

pub fn validate_rewrite_rule(rule: &RewriteRule) -> Result<(), ProxyError> {
    if rule.name.trim().is_empty() {
        return Err(ProxyError::InvalidRule(
            "rule name must not be empty".to_owned(),
        ));
    }

    for condition in &rule.conditions {
        validate_condition(condition)?;
    }

    for action in &rule.actions {
        validate_rewrite_action(action, rule.direction)?;
    }

    Ok(())
}

pub fn validate_rewrite_action(
    action: &RewriteAction,
    direction: Direction,
) -> Result<(), ProxyError> {
    match action {
        RewriteAction::SetHeader { name, .. } => validate_header_name(name),
        RewriteAction::AddHeader { name, .. } => validate_header_name(name),
        RewriteAction::RemoveHeader { name } => validate_header_name(name),
        RewriteAction::ReplaceInHeader {
            name,
            pattern,
            is_regex,
            ..
        } => {
            validate_header_name(name)?;
            if *is_regex {
                compile_regex(pattern)?;
            }
            Ok(())
        }
        RewriteAction::RewritePath {
            pattern, is_regex, ..
        } => {
            if *is_regex {
                compile_regex(pattern)?;
            }
            Ok(())
        }
        RewriteAction::SetQueryParam { key, .. } => validate_query_key(key),
        RewriteAction::RemoveQueryParam { key } => validate_query_key(key),
        RewriteAction::ReplaceBody {
            pattern, is_regex, ..
        } => {
            if *is_regex {
                compile_regex(pattern)?;
            }
            Ok(())
        }
        RewriteAction::PatchJson {
            pointer,
            op,
            value_json,
        } => {
            let _ = JsonPointer::parse(pointer)?;
            if *op == JsonPatchOp::Set {
                let Some(raw_value) = value_json.as_deref() else {
                    return Err(ProxyError::InvalidRule(
                        "PatchJson Set action requires valueJson".to_owned(),
                    ));
                };
                serde_json::from_str::<Value>(raw_value).map_err(|error| {
                    ProxyError::Validation(format!(
                        "invalid JSON value in PatchJson action: {error}"
                    ))
                })?;
            }
            Ok(())
        }
        RewriteAction::SetStatus { code } => {
            if direction != Direction::Response {
                return Err(ProxyError::InvalidRule(
                    "SetStatus action is only valid for response rules".to_owned(),
                ));
            }
            validate_status_code(*code)
        }
        RewriteAction::MockResponse {
            status, headers, ..
        } => {
            if direction != Direction::Request {
                return Err(ProxyError::InvalidRule(
                    "MockResponse action is only valid for request rules".to_owned(),
                ));
            }
            validate_status_code(*status)?;
            for header in headers {
                validate_header_name(&header.name)?;
            }
            Ok(())
        }
    }
}

fn validate_header_name(name: &str) -> Result<(), ProxyError> {
    if name.trim().is_empty() {
        return Err(ProxyError::InvalidRule(
            "header name must not be empty".to_owned(),
        ));
    }

    Ok(())
}

fn validate_query_key(key: &str) -> Result<(), ProxyError> {
    if key.trim().is_empty() {
        return Err(ProxyError::InvalidRule(
            "query parameter key must not be empty".to_owned(),
        ));
    }

    Ok(())
}

fn validate_status_code(code: u16) -> Result<(), ProxyError> {
    if !(100..=599).contains(&code) {
        return Err(ProxyError::InvalidRule(format!(
            "status code {code} must be between 100 and 599"
        )));
    }

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonPointer {
    raw: String,
    tokens: Vec<String>,
}

impl JsonPointer {
    pub fn parse(pointer: &str) -> Result<Self, ProxyError> {
        if pointer.is_empty() {
            return Ok(Self {
                raw: String::new(),
                tokens: Vec::new(),
            });
        }

        if !pointer.starts_with('/') {
            return Err(ProxyError::InvalidJsonPointer(format!(
                "JSON pointer must start with '/': '{pointer}'"
            )));
        }

        let mut tokens = Vec::new();
        for raw_token in pointer[1..].split('/') {
            tokens.push(unescape_pointer_token(raw_token, pointer)?);
        }

        Ok(Self {
            raw: pointer.to_owned(),
            tokens,
        })
    }

    pub fn tokens(&self) -> &[String] {
        &self.tokens
    }

    pub fn is_root(&self) -> bool {
        self.tokens.is_empty()
    }
}

impl fmt::Display for JsonPointer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.raw)
    }
}

fn unescape_pointer_token(raw_token: &str, full_pointer: &str) -> Result<String, ProxyError> {
    let mut output = String::with_capacity(raw_token.len());
    let mut characters = raw_token.chars();

    while let Some(character) = characters.next() {
        if character == '~' {
            match characters.next() {
                Some('0') => output.push('~'),
                Some('1') => output.push('/'),
                _ => {
                    return Err(ProxyError::InvalidJsonPointer(format!(
                        "invalid escape sequence in JSON pointer '{full_pointer}'"
                    )))
                }
            }
        } else {
            output.push(character);
        }
    }

    Ok(output)
}

pub fn set_json_pointer(
    root: &mut Value,
    pointer: &JsonPointer,
    value: Value,
) -> Result<(), ProxyError> {
    if pointer.is_root() {
        *root = value;
        return Ok(());
    }

    let (parent_tokens, last_tokens) = pointer.tokens.split_at(pointer.tokens.len() - 1);
    let last_token = &last_tokens[0];
    let parent = resolve_pointer_mut(root, parent_tokens, pointer)?;

    match parent {
        Value::Object(map) => {
            map.insert(last_token.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            if last_token == "-" {
                items.push(value);
                return Ok(());
            }

            let index = parse_array_index(last_token, pointer)?;
            if index < items.len() {
                items[index] = value;
            } else if index == items.len() {
                items.push(value);
            } else {
                return Err(ProxyError::InvalidJsonPointer(format!(
                    "array index {index} out of bounds for JSON pointer '{pointer}'"
                )));
            }

            Ok(())
        }
        _ => Err(ProxyError::InvalidJsonPointer(format!(
            "cannot set child of scalar value at JSON pointer '{pointer}'"
        ))),
    }
}

pub fn remove_json_pointer(root: &mut Value, pointer: &JsonPointer) -> Result<Value, ProxyError> {
    if pointer.is_root() {
        return Err(ProxyError::InvalidJsonPointer(
            "cannot remove the root JSON document".to_owned(),
        ));
    }

    let (parent_tokens, last_tokens) = pointer.tokens.split_at(pointer.tokens.len() - 1);
    let last_token = &last_tokens[0];
    let parent = resolve_pointer_mut(root, parent_tokens, pointer)?;

    match parent {
        Value::Object(map) => map.remove(last_token).ok_or_else(|| {
            ProxyError::InvalidJsonPointer(format!(
                "path does not exist at JSON pointer '{pointer}'"
            ))
        }),
        Value::Array(items) => {
            let index = parse_array_index(last_token, pointer)?;
            if index >= items.len() {
                return Err(ProxyError::InvalidJsonPointer(format!(
                    "array index {index} out of bounds for JSON pointer '{pointer}'"
                )));
            }

            Ok(items.remove(index))
        }
        _ => Err(ProxyError::InvalidJsonPointer(format!(
            "cannot remove child of scalar value at JSON pointer '{pointer}'"
        ))),
    }
}

fn resolve_pointer_mut<'a>(
    root: &'a mut Value,
    tokens: &[String],
    pointer: &JsonPointer,
) -> Result<&'a mut Value, ProxyError> {
    let mut current = root;

    for token in tokens {
        match current {
            Value::Object(map) => {
                current = map.get_mut(token).ok_or_else(|| {
                    ProxyError::InvalidJsonPointer(format!(
                        "path does not exist at JSON pointer '{pointer}'"
                    ))
                })?;
            }
            Value::Array(items) => {
                let index = parse_array_index(token, pointer)?;
                current = items.get_mut(index).ok_or_else(|| {
                    ProxyError::InvalidJsonPointer(format!(
                        "array index {index} out of bounds for JSON pointer '{pointer}'"
                    ))
                })?;
            }
            _ => {
                return Err(ProxyError::InvalidJsonPointer(format!(
                    "cannot traverse scalar value at JSON pointer '{pointer}'"
                )))
            }
        }
    }

    Ok(current)
}

fn parse_array_index(token: &str, pointer: &JsonPointer) -> Result<usize, ProxyError> {
    if token.is_empty() {
        return Err(ProxyError::InvalidJsonPointer(format!(
            "empty array index in JSON pointer '{pointer}'"
        )));
    }

    if token.len() > 1 && token.starts_with('0') {
        return Err(ProxyError::InvalidJsonPointer(format!(
            "leading zero in array index '{token}' for JSON pointer '{pointer}'"
        )));
    }

    if !token.chars().all(|character| character.is_ascii_digit()) {
        return Err(ProxyError::InvalidJsonPointer(format!(
            "invalid array index '{token}' in JSON pointer '{pointer}'"
        )));
    }

    token.parse::<usize>().map_err(|_| {
        ProxyError::InvalidJsonPointer(format!(
            "array index '{token}' out of range in JSON pointer '{pointer}'"
        ))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::codec::{decode_body, encode_body};
    use crate::types::{Combinator, Condition, ConditionField, MatchMode};

    fn header(name: &str, value: &str) -> HttpHeader {
        HttpHeader {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    fn condition(field: ConditionField, match_mode: MatchMode, value: &str) -> Condition {
        Condition {
            field,
            header_name: None,
            match_mode,
            value: value.to_owned(),
            case_sensitive: true,
            negate: false,
        }
    }

    fn rule(
        id: &str,
        direction: Direction,
        sort_order: i32,
        conditions: Vec<Condition>,
        actions: Vec<RewriteAction>,
    ) -> RewriteRule {
        RewriteRule {
            id: RuleId(id.to_owned()),
            name: id.to_owned(),
            enabled: true,
            sort_order,
            direction,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions,
            actions,
        }
    }

    fn unconditional_rule(
        id: &str,
        direction: Direction,
        sort_order: i32,
        actions: Vec<RewriteAction>,
    ) -> RewriteRule {
        rule(id, direction, sort_order, Vec::new(), actions)
    }

    fn query_pairs(url: &str) -> Vec<(String, String)> {
        Url::parse(url)
            .expect("parse url")
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect()
    }

    #[test]
    fn set_header_replaces_existing_and_removes_duplicates() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/api",
            vec![
                header("content-type", "text/plain"),
                header("X-Dup", "first"),
                header("x-dup", "second"),
                header("X-Keep", "yes"),
            ],
            Vec::new(),
        );

        let rules = vec![unconditional_rule(
            "set-dup",
            Direction::Request,
            0,
            vec![RewriteAction::SetHeader {
                name: "X-Dup".to_owned(),
                value: "final".to_owned(),
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply rules");
        assert!(outcome.modified);
        assert_eq!(outcome.matched_rule_ids, vec![RuleId("set-dup".to_owned())]);

        let dup_headers: Vec<&HttpHeader> = message
            .headers
            .iter()
            .filter(|value| value.name.eq_ignore_ascii_case("x-dup"))
            .collect();
        assert_eq!(dup_headers.len(), 1);
        assert_eq!(dup_headers[0].name, "X-Dup");
        assert_eq!(dup_headers[0].value, "final");
        assert!(message
            .headers
            .iter()
            .any(|value| value.name == "content-type" && value.value == "text/plain"));
        assert!(message
            .headers
            .iter()
            .any(|value| value.name == "X-Keep" && value.value == "yes"));

        let second_outcome = apply_rewrite_rules(&rules, &mut message).expect("apply again");
        assert!(!second_outcome.modified);
    }

    #[test]
    fn add_header_preserves_existing_headers() {
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/",
            200,
            vec![header("Set-Cookie", "a=1")],
            Vec::new(),
        );

        let rules = vec![unconditional_rule(
            "add-cookie",
            Direction::Response,
            0,
            vec![RewriteAction::AddHeader {
                name: "Set-Cookie".to_owned(),
                value: "b=2".to_owned(),
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply rules");
        assert!(outcome.modified);
        let cookies: Vec<&str> = message
            .headers
            .iter()
            .filter(|value| value.name.eq_ignore_ascii_case("set-cookie"))
            .map(|value| value.value.as_str())
            .collect();
        assert_eq!(cookies, vec!["a=1", "b=2"]);
    }

    #[test]
    fn remove_header_is_case_insensitive() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/",
            vec![header("X-Remove", "1"), header("X-Keep", "2")],
            Vec::new(),
        );

        let rules = vec![unconditional_rule(
            "remove",
            Direction::Request,
            0,
            vec![RewriteAction::RemoveHeader {
                name: "x-remove".to_owned(),
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply rules");
        assert!(outcome.modified);
        assert!(!message
            .headers
            .iter()
            .any(|value| value.name.eq_ignore_ascii_case("x-remove")));
        assert!(message.header("X-Keep").is_some());
    }

    #[test]
    fn replace_in_header_handles_literal_and_regex_with_captures() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/",
            vec![
                header("X-Url", "http://old-host/api/v1/items"),
                header("X-Id", "item-42"),
            ],
            Vec::new(),
        );

        let rules = vec![unconditional_rule(
            "headers",
            Direction::Request,
            0,
            vec![
                RewriteAction::ReplaceInHeader {
                    name: "x-url".to_owned(),
                    pattern: "old-host".to_owned(),
                    replacement: "new-host".to_owned(),
                    is_regex: false,
                },
                RewriteAction::ReplaceInHeader {
                    name: "X-Id".to_owned(),
                    pattern: r"item-(\d+)".to_owned(),
                    replacement: "id-$1".to_owned(),
                    is_regex: true,
                },
            ],
        )];

        apply_rewrite_rules(&rules, &mut message).expect("apply rules");
        assert_eq!(
            message.header("X-Url"),
            Some("http://new-host/api/v1/items")
        );
        assert_eq!(message.header("X-Id"), Some("id-42"));
    }

    #[test]
    fn rewrite_path_handles_literal_and_regex_and_preserves_query() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/api/v1/users?page=2",
            Vec::new(),
            Vec::new(),
        );

        let literal_rules = vec![unconditional_rule(
            "path-literal",
            Direction::Request,
            0,
            vec![RewriteAction::RewritePath {
                pattern: "/api/v1".to_owned(),
                replacement: "/api/v2".to_owned(),
                is_regex: false,
            }],
        )];

        apply_rewrite_rules(&literal_rules, &mut message).expect("apply literal");
        assert_eq!(message.url, "https://example.com/api/v2/users?page=2");

        let regex_rules = vec![unconditional_rule(
            "path-regex",
            Direction::Request,
            0,
            vec![RewriteAction::RewritePath {
                pattern: r"^/api/v2/users$".to_owned(),
                replacement: "/profiles/42".to_owned(),
                is_regex: true,
            }],
        )];

        apply_rewrite_rules(&regex_rules, &mut message).expect("apply regex");
        assert_eq!(message.url, "https://example.com/profiles/42?page=2");
    }

    #[test]
    fn query_params_can_be_set_and_removed() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/search?q=old&page=1&q=dup",
            Vec::new(),
            Vec::new(),
        );

        let set_rules = vec![unconditional_rule(
            "set-query",
            Direction::Request,
            0,
            vec![
                RewriteAction::SetQueryParam {
                    key: "q".to_owned(),
                    value: "new".to_owned(),
                },
                RewriteAction::SetQueryParam {
                    key: "sort".to_owned(),
                    value: "asc".to_owned(),
                },
            ],
        )];

        let outcome = apply_rewrite_rules(&set_rules, &mut message).expect("set params");
        assert!(outcome.modified);
        assert_eq!(
            query_pairs(&message.url),
            vec![
                ("q".to_owned(), "new".to_owned()),
                ("page".to_owned(), "1".to_owned()),
                ("sort".to_owned(), "asc".to_owned()),
            ]
        );

        let remove_rules = vec![unconditional_rule(
            "remove-query",
            Direction::Request,
            0,
            vec![
                RewriteAction::RemoveQueryParam {
                    key: "q".to_owned(),
                },
                RewriteAction::RemoveQueryParam {
                    key: "page".to_owned(),
                },
            ],
        )];

        apply_rewrite_rules(&remove_rules, &mut message).expect("remove params");
        assert_eq!(
            query_pairs(&message.url),
            vec![("sort".to_owned(), "asc".to_owned())]
        );

        let remove_last = vec![unconditional_rule(
            "remove-last",
            Direction::Request,
            0,
            vec![RewriteAction::RemoveQueryParam {
                key: "sort".to_owned(),
            }],
        )];
        apply_rewrite_rules(&remove_last, &mut message).expect("remove last param");
        assert_eq!(message.url, "https://example.com/search");

        let noop = apply_rewrite_rules(&remove_last, &mut message).expect("noop");
        assert!(!noop.modified);
    }

    #[test]
    fn set_query_param_encodes_values_and_preserves_other_params() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/search?name=John%20Doe&x=1",
            Vec::new(),
            Vec::new(),
        );

        let rules = vec![unconditional_rule(
            "set-name",
            Direction::Request,
            0,
            vec![RewriteAction::SetQueryParam {
                key: "name".to_owned(),
                value: "Jane Doe & Co".to_owned(),
            }],
        )];
        apply_rewrite_rules(&rules, &mut message).expect("set param");

        assert_eq!(
            query_pairs(&message.url),
            vec![
                ("name".to_owned(), "Jane Doe & Co".to_owned()),
                ("x".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn replace_body_plain_literal_and_regex_updates_content_length() {
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/text",
            200,
            vec![header("Content-Length", "11")],
            b"hello world".to_vec(),
        );

        let literal_rules = vec![unconditional_rule(
            "body-literal",
            Direction::Response,
            0,
            vec![RewriteAction::ReplaceBody {
                pattern: "world".to_owned(),
                replacement: "mandar".to_owned(),
                is_regex: false,
            }],
        )];
        let outcome = apply_rewrite_rules(&literal_rules, &mut message).expect("literal body");
        assert!(outcome.modified);
        assert_eq!(message.body, b"hello mandar");
        assert_eq!(message.header("Content-Length"), Some("12"));

        let regex_rules = vec![unconditional_rule(
            "body-regex",
            Direction::Response,
            0,
            vec![RewriteAction::ReplaceBody {
                pattern: r"^(hello) (\w+)$".to_owned(),
                replacement: "$2 $1".to_owned(),
                is_regex: true,
            }],
        )];
        apply_rewrite_rules(&regex_rules, &mut message).expect("regex body");
        assert_eq!(message.body, b"mandar hello");
        assert_eq!(message.header("Content-Length"), Some("12"));
    }

    #[test]
    fn replace_body_transparently_decodes_and_reencodes_compressed_bodies() {
        for encoding in ["gzip", "deflate", "br", "zstd"] {
            let original_text = "hello old compressed world";
            let compressed =
                encode_body(Some(encoding), original_text.as_bytes()).expect("encode body");
            let compressed_len = compressed.len();
            let mut message = MutableHttpMessage::response(
                "GET",
                "https://example.com/data",
                200,
                vec![
                    header("Content-Encoding", encoding),
                    header("Transfer-Encoding", "chunked"),
                    header("Content-Length", &compressed_len.to_string()),
                ],
                compressed,
            );

            let rules = vec![unconditional_rule(
                "compressed-replace",
                Direction::Response,
                0,
                vec![RewriteAction::ReplaceBody {
                    pattern: "old".to_owned(),
                    replacement: "new".to_owned(),
                    is_regex: false,
                }],
            )];

            let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply rewrite");
            assert!(outcome.modified, "expected modification for {encoding}");
            assert_eq!(message.header("Content-Encoding"), Some(encoding));
            assert_eq!(
                message.header("Content-Length"),
                Some(message.body.len().to_string().as_str())
            );
            assert!(message.header("Transfer-Encoding").is_none());

            let decoded = decode_body(Some(encoding), &message.body, 1024 * 1024)
                .expect("decode rewritten body");
            assert_eq!(decoded, b"hello new compressed world");
        }
    }

    #[test]
    fn replace_body_noop_preserves_compressed_bytes_and_headers() {
        let compressed = encode_body(Some("gzip"), b"hello compressed world").expect("encode body");
        let original_blob = compressed.clone();
        let original_length = compressed.len().to_string();
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/data",
            200,
            vec![
                header("Content-Encoding", "gzip"),
                header("Content-Length", &original_length),
            ],
            compressed,
        );

        let rules = vec![unconditional_rule(
            "no-match",
            Direction::Response,
            0,
            vec![RewriteAction::ReplaceBody {
                pattern: "absent".to_owned(),
                replacement: "value".to_owned(),
                is_regex: false,
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply rewrite");
        assert!(!outcome.modified);
        assert_eq!(message.body, original_blob);
        assert_eq!(
            message.header("Content-Length"),
            Some(original_length.as_str())
        );
        assert_eq!(message.header("Content-Encoding"), Some("gzip"));
    }

    #[test]
    fn replace_body_rejects_binary_body() {
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/bin",
            200,
            Vec::new(),
            vec![0xff, 0xfe, 0x00, 0x01],
        );

        let rules = vec![unconditional_rule(
            "binary",
            Direction::Response,
            0,
            vec![RewriteAction::ReplaceBody {
                pattern: "a".to_owned(),
                replacement: "b".to_owned(),
                is_regex: false,
            }],
        )];

        let error = apply_rewrite_rules(&rules, &mut message).expect_err("binary body");
        assert!(matches!(error, ProxyError::Codec(_)));
    }

    #[test]
    fn patch_json_supports_nested_objects_and_array_indices() {
        let initial_body = json!({
            "user": {"name": "alice", "roles": ["user", "admin"]},
            "items": [1, 2]
        });
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/user",
            200,
            vec![header("Content-Type", "application/json")],
            serde_json::to_vec(&initial_body).expect("serialize initial"),
        );

        let rules = vec![unconditional_rule(
            "json-patch",
            Direction::Response,
            0,
            vec![
                RewriteAction::PatchJson {
                    pointer: "/user/name".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("\"bob\"".to_owned()),
                },
                RewriteAction::PatchJson {
                    pointer: "/user/roles/1".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("\"owner\"".to_owned()),
                },
                RewriteAction::PatchJson {
                    pointer: "/items/-".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("3".to_owned()),
                },
                RewriteAction::PatchJson {
                    pointer: "/items/0".to_owned(),
                    op: JsonPatchOp::Remove,
                    value_json: None,
                },
                RewriteAction::PatchJson {
                    pointer: "/user/title".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("\"engineer\"".to_owned()),
                },
            ],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("apply json patch");
        assert!(outcome.modified);

        let rewritten: Value = serde_json::from_slice(&message.body).expect("parse json");
        assert_eq!(
            rewritten,
            json!({
                "user": {
                    "name": "bob",
                    "roles": ["user", "owner"],
                    "title": "engineer"
                },
                "items": [2, 3]
            })
        );
        assert_eq!(
            message.header("Content-Length"),
            Some(message.body.len().to_string().as_str())
        );
    }

    #[test]
    fn patch_json_supports_replacing_whole_document_via_root_pointer() {
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/json",
            200,
            Vec::new(),
            b"{\"old\":true}".to_vec(),
        );

        let rules = vec![unconditional_rule(
            "root-replace",
            Direction::Response,
            0,
            vec![RewriteAction::PatchJson {
                pointer: String::new(),
                op: JsonPatchOp::Set,
                value_json: Some("{\"replaced\":1}".to_owned()),
            }],
        )];

        apply_rewrite_rules(&rules, &mut message).expect("replace root");
        let rewritten: Value = serde_json::from_slice(&message.body).expect("parse json");
        assert_eq!(rewritten, json!({"replaced": 1}));
    }

    #[test]
    fn patch_json_works_on_compressed_body() {
        let compressed =
            encode_body(Some("gzip"), b"{\"a\":{\"b\":1}}").expect("encode compressed json");
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/json",
            200,
            vec![header("Content-Encoding", "gzip")],
            compressed,
        );

        let rules = vec![unconditional_rule(
            "patch-gzip",
            Direction::Response,
            0,
            vec![RewriteAction::PatchJson {
                pointer: "/a/b".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("123".to_owned()),
            }],
        )];

        apply_rewrite_rules(&rules, &mut message).expect("patch compressed");
        assert_eq!(message.header("Content-Encoding"), Some("gzip"));
        let decoded = decode_body(Some("gzip"), &message.body, 1024).expect("decode json");
        let value: Value = serde_json::from_slice(&decoded).expect("parse json");
        assert_eq!(value, json!({"a": {"b": 123}}));
    }

    #[test]
    fn patch_json_same_value_is_not_modified() {
        let original_text = "{\n  \"a\": 1\n}";
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/json",
            200,
            Vec::new(),
            original_text.as_bytes().to_vec(),
        );

        let rules = vec![unconditional_rule(
            "same",
            Direction::Response,
            0,
            vec![RewriteAction::PatchJson {
                pointer: "/a".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("1".to_owned()),
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("no-op patch");
        assert!(!outcome.modified);
        assert_eq!(message.body, original_text.as_bytes());
    }

    #[test]
    fn patch_json_reports_pointer_and_json_errors() {
        let cases: Vec<(RewriteAction, &str)> = vec![
            (
                RewriteAction::PatchJson {
                    pointer: "missing-slash".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("1".to_owned()),
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/arr/01".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("1".to_owned()),
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/arr/5".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("1".to_owned()),
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/missing/key".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("1".to_owned()),
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/a~2b".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("1".to_owned()),
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/missing".to_owned(),
                    op: JsonPatchOp::Remove,
                    value_json: None,
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: String::new(),
                    op: JsonPatchOp::Remove,
                    value_json: None,
                },
                "invalid",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/a".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: None,
                },
                "invalid_rule",
            ),
            (
                RewriteAction::PatchJson {
                    pointer: "/a".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("{bad".to_owned()),
                },
                "validation",
            ),
        ];

        for (action, expected_kind) in cases {
            let mut message = MutableHttpMessage::response(
                "GET",
                "https://example.com/json",
                200,
                Vec::new(),
                b"{\"a\":1,\"arr\":[1,2]}".to_vec(),
            );
            let rules = vec![unconditional_rule(
                "case",
                Direction::Response,
                0,
                vec![action],
            )];
            let error = apply_rewrite_rules(&rules, &mut message).expect_err("expected error");
            match expected_kind {
                "invalid" => assert!(matches!(error, ProxyError::InvalidJsonPointer(_))),
                "invalid_rule" => assert!(matches!(error, ProxyError::InvalidRule(_))),
                "validation" => assert!(matches!(error, ProxyError::Validation(_))),
                _ => unreachable!(),
            }
        }

        let mut non_json_message = MutableHttpMessage::response(
            "GET",
            "https://example.com/json",
            200,
            Vec::new(),
            b"not json".to_vec(),
        );
        let rules = vec![unconditional_rule(
            "bad-body",
            Direction::Response,
            0,
            vec![RewriteAction::PatchJson {
                pointer: "/a".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("1".to_owned()),
            }],
        )];
        let error = apply_rewrite_rules(&rules, &mut non_json_message).expect_err("non json");
        assert!(matches!(error, ProxyError::Validation(_)));
    }

    #[test]
    fn json_pointer_parses_escaped_tokens() {
        let pointer = JsonPointer::parse("/a~0b~1c").expect("parse pointer");
        assert_eq!(pointer.tokens(), &["a~b/c".to_owned()]);

        let mut document = json!({"a~b/c": 1});
        set_json_pointer(&mut document, &pointer, json!(2)).expect("escaped key");
        assert_eq!(document, json!({"a~b/c": 2}));

        let slash_pointer = JsonPointer::parse("/a~1b").expect("parse slash pointer");
        let mut slash_document = json!({"a/b": 1});
        set_json_pointer(&mut slash_document, &slash_pointer, json!(2)).expect("set escaped slash");
        assert_eq!(slash_document, json!({"a/b": 2}));
    }

    #[test]
    fn set_status_updates_response_and_validates_direction_and_range() {
        let mut response = MutableHttpMessage::response(
            "GET",
            "https://example.com/",
            200,
            Vec::new(),
            Vec::new(),
        );
        let response_rule = unconditional_rule(
            "status",
            Direction::Response,
            0,
            vec![RewriteAction::SetStatus { code: 418 }],
        );
        let outcome = apply_rewrite_rules(&[response_rule], &mut response).expect("set status");
        assert!(outcome.modified);
        assert_eq!(response.status, Some(418));

        let mut request =
            MutableHttpMessage::request("GET", "https://example.com/", Vec::new(), Vec::new());
        let invalid_request_rule = unconditional_rule(
            "bad-status",
            Direction::Request,
            0,
            vec![RewriteAction::SetStatus { code: 201 }],
        );
        let error = apply_rewrite_rules(&[invalid_request_rule], &mut request)
            .expect_err("request status rejected");
        assert!(matches!(error, ProxyError::InvalidRule(_)));

        let mut response_invalid = MutableHttpMessage::response(
            "GET",
            "https://example.com/",
            200,
            Vec::new(),
            Vec::new(),
        );
        let invalid_code_rule = unconditional_rule(
            "bad-code",
            Direction::Response,
            0,
            vec![RewriteAction::SetStatus { code: 99 }],
        );
        let error = apply_rewrite_rules(&[invalid_code_rule], &mut response_invalid)
            .expect_err("invalid status code");
        assert!(matches!(error, ProxyError::InvalidRule(_)));
    }

    #[test]
    fn mock_response_short_circuits_subsequent_rules() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/api/users",
            Vec::new(),
            Vec::new(),
        );

        let rules = vec![
            unconditional_rule(
                "mock",
                Direction::Request,
                0,
                vec![
                    RewriteAction::MockResponse {
                        status: 418,
                        headers: vec![header("Content-Type", "application/json")],
                        body: "{\"mocked\":true}".to_owned(),
                    },
                    RewriteAction::AddHeader {
                        name: "X-After-Mock".to_owned(),
                        value: "ignored".to_owned(),
                    },
                ],
            ),
            unconditional_rule(
                "later",
                Direction::Request,
                1,
                vec![RewriteAction::AddHeader {
                    name: "X-Later".to_owned(),
                    value: "ignored".to_owned(),
                }],
            ),
        ];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("mock response");
        assert!(outcome.modified);
        assert_eq!(outcome.matched_rule_ids, vec![RuleId("mock".to_owned())]);
        assert_eq!(
            outcome.mock_response,
            Some(MockResponse {
                status: 418,
                headers: vec![header("Content-Type", "application/json")],
                body: "{\"mocked\":true}".to_owned(),
            })
        );
        assert!(message.headers.is_empty());
        assert!(message.mock_response.is_some());

        let mut response = MutableHttpMessage::response(
            "GET",
            "https://example.com/",
            200,
            Vec::new(),
            Vec::new(),
        );
        let invalid_mock = unconditional_rule(
            "bad-mock",
            Direction::Response,
            0,
            vec![RewriteAction::MockResponse {
                status: 200,
                headers: Vec::new(),
                body: String::new(),
            }],
        );
        let error = apply_rewrite_rules(&[invalid_mock], &mut response)
            .expect_err("mock in response rejected");
        assert!(matches!(error, ProxyError::InvalidRule(_)));
    }

    #[test]
    fn rules_run_in_order_against_modified_message_and_respect_stop_on_match() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/api/v1/users",
            Vec::new(),
            Vec::new(),
        );

        let disabled = RewriteRule {
            enabled: false,
            ..unconditional_rule(
                "disabled",
                Direction::Request,
                0,
                vec![RewriteAction::AddHeader {
                    name: "X-Disabled".to_owned(),
                    value: "no".to_owned(),
                }],
            )
        };
        let response_only = unconditional_rule(
            "response",
            Direction::Response,
            1,
            vec![RewriteAction::AddHeader {
                name: "X-Response".to_owned(),
                value: "no".to_owned(),
            }],
        );
        let first = unconditional_rule(
            "first",
            Direction::Request,
            2,
            vec![
                RewriteAction::RewritePath {
                    pattern: "/api/v1".to_owned(),
                    replacement: "/api/v2".to_owned(),
                    is_regex: false,
                },
                RewriteAction::AddHeader {
                    name: "X-First".to_owned(),
                    value: "yes".to_owned(),
                },
            ],
        );
        let second = rule(
            "second",
            Direction::Request,
            3,
            vec![condition(
                ConditionField::Path,
                MatchMode::Exact,
                "/api/v2/users",
            )],
            vec![RewriteAction::AddHeader {
                name: "X-Second".to_owned(),
                value: "yes".to_owned(),
            }],
        );
        let stopping = RewriteRule {
            stop_on_match: true,
            ..rule(
                "stopping",
                Direction::Request,
                4,
                vec![condition(
                    ConditionField::Path,
                    MatchMode::Exact,
                    "/api/v2/users",
                )],
                vec![RewriteAction::AddHeader {
                    name: "X-Stop".to_owned(),
                    value: "yes".to_owned(),
                }],
            )
        };
        let after_stop = unconditional_rule(
            "after-stop",
            Direction::Request,
            5,
            vec![RewriteAction::AddHeader {
                name: "X-AfterStop".to_owned(),
                value: "no".to_owned(),
            }],
        );

        let outcome = apply_rewrite_rules(
            &[after_stop, stopping, second, first, response_only, disabled],
            &mut message,
        )
        .expect("apply ordered rules");

        assert!(outcome.modified);
        assert_eq!(
            outcome.matched_rule_ids,
            vec![
                RuleId("first".to_owned()),
                RuleId("second".to_owned()),
                RuleId("stopping".to_owned()),
            ]
        );
        assert_eq!(message.url, "https://example.com/api/v2/users");
        assert_eq!(message.header("X-First"), Some("yes"));
        assert_eq!(message.header("X-Second"), Some("yes"));
        assert_eq!(message.header("X-Stop"), Some("yes"));
        assert!(message.header("X-Disabled").is_none());
        assert!(message.header("X-Response").is_none());
        assert!(message.header("X-AfterStop").is_none());
    }

    #[test]
    fn conditions_can_match_compressed_body() {
        let compressed =
            encode_body(Some("gzip"), b"{\"flag\":true}").expect("encode compressed body");
        let mut message = MutableHttpMessage::response(
            "GET",
            "https://example.com/flag",
            200,
            vec![header("Content-Encoding", "gzip")],
            compressed,
        );

        let rules = vec![rule(
            "body-flag",
            Direction::Response,
            0,
            vec![condition(
                ConditionField::Body,
                MatchMode::Contains,
                "\"flag\":true",
            )],
            vec![RewriteAction::SetHeader {
                name: "X-Body-Matched".to_owned(),
                value: "yes".to_owned(),
            }],
        )];

        let outcome = apply_rewrite_rules(&rules, &mut message).expect("match compressed body");
        assert!(outcome.modified);
        assert_eq!(message.header("X-Body-Matched"), Some("yes"));
    }

    #[test]
    fn invalid_regex_condition_returns_error_when_applying_rules() {
        let mut message =
            MutableHttpMessage::request("GET", "https://example.com/", Vec::new(), Vec::new());
        let rules = vec![rule(
            "bad-regex",
            Direction::Request,
            0,
            vec![condition(ConditionField::Path, MatchMode::Regex, "([a-z")],
            Vec::new(),
        )];

        let error = apply_rewrite_rules(&rules, &mut message).expect_err("bad regex");
        assert!(matches!(error, ProxyError::InvalidRegex(_)));
    }

    #[test]
    fn validate_rewrite_rule_checks_names_actions_and_directions() {
        let base_request = rule("rule", Direction::Request, 0, Vec::new(), Vec::new());
        let base_response = rule("rule", Direction::Response, 0, Vec::new(), Vec::new());

        let empty_name = RewriteRule {
            name: "   ".to_owned(),
            ..base_request.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&empty_name),
            Err(ProxyError::InvalidRule(_))
        ));

        let invalid_regex_cases = vec![
            RewriteAction::ReplaceInHeader {
                name: "X-A".to_owned(),
                pattern: "([".to_owned(),
                replacement: "x".to_owned(),
                is_regex: true,
            },
            RewriteAction::RewritePath {
                pattern: "([".to_owned(),
                replacement: "x".to_owned(),
                is_regex: true,
            },
            RewriteAction::ReplaceBody {
                pattern: "([".to_owned(),
                replacement: "x".to_owned(),
                is_regex: true,
            },
        ];
        for action in invalid_regex_cases {
            let candidate = RewriteRule {
                actions: vec![action],
                ..base_request.clone()
            };
            assert!(matches!(
                validate_rewrite_rule(&candidate),
                Err(ProxyError::InvalidRegex(_))
            ));
        }

        let status_in_request = RewriteRule {
            actions: vec![RewriteAction::SetStatus { code: 200 }],
            ..base_request.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&status_in_request),
            Err(ProxyError::InvalidRule(_))
        ));

        let mock_in_response = RewriteRule {
            actions: vec![RewriteAction::MockResponse {
                status: 200,
                headers: Vec::new(),
                body: String::new(),
            }],
            ..base_response.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&mock_in_response),
            Err(ProxyError::InvalidRule(_))
        ));

        let bad_pointer = RewriteRule {
            actions: vec![RewriteAction::PatchJson {
                pointer: "nope".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("1".to_owned()),
            }],
            ..base_response.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&bad_pointer),
            Err(ProxyError::InvalidJsonPointer(_))
        ));

        let missing_value = RewriteRule {
            actions: vec![RewriteAction::PatchJson {
                pointer: "/a".to_owned(),
                op: JsonPatchOp::Set,
                value_json: None,
            }],
            ..base_response.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&missing_value),
            Err(ProxyError::InvalidRule(_))
        ));

        let bad_value = RewriteRule {
            actions: vec![RewriteAction::PatchJson {
                pointer: "/a".to_owned(),
                op: JsonPatchOp::Set,
                value_json: Some("{bad".to_owned()),
            }],
            ..base_response.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&bad_value),
            Err(ProxyError::Validation(_))
        ));

        let empty_header = RewriteRule {
            actions: vec![RewriteAction::SetHeader {
                name: " ".to_owned(),
                value: "v".to_owned(),
            }],
            ..base_request.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&empty_header),
            Err(ProxyError::InvalidRule(_))
        ));

        let empty_query_key = RewriteRule {
            actions: vec![RewriteAction::SetQueryParam {
                key: "".to_owned(),
                value: "v".to_owned(),
            }],
            ..base_request.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&empty_query_key),
            Err(ProxyError::InvalidRule(_))
        ));

        let invalid_status = RewriteRule {
            actions: vec![RewriteAction::SetStatus { code: 99 }],
            ..base_response.clone()
        };
        assert!(matches!(
            validate_rewrite_rule(&invalid_status),
            Err(ProxyError::InvalidRule(_))
        ));

        let valid_request = RewriteRule {
            actions: vec![
                RewriteAction::SetHeader {
                    name: "X-Test".to_owned(),
                    value: "1".to_owned(),
                },
                RewriteAction::ReplaceBody {
                    pattern: "a".to_owned(),
                    replacement: "b".to_owned(),
                    is_regex: true,
                },
                RewriteAction::MockResponse {
                    status: 200,
                    headers: vec![header("Content-Type", "text/plain")],
                    body: "ok".to_owned(),
                },
            ],
            ..base_request
        };
        assert!(validate_rewrite_rule(&valid_request).is_ok());

        let valid_response = RewriteRule {
            actions: vec![
                RewriteAction::PatchJson {
                    pointer: "/a/0".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("true".to_owned()),
                },
                RewriteAction::SetStatus { code: 201 },
            ],
            ..base_response
        };
        assert!(validate_rewrite_rule(&valid_response).is_ok());
    }

    #[test]
    fn invalid_regex_replace_in_header_returns_error_at_apply_time() {
        let mut message = MutableHttpMessage::request(
            "GET",
            "https://example.com/",
            vec![header("X-Test", "value")],
            Vec::new(),
        );
        let rules = vec![unconditional_rule(
            "bad-header-regex",
            Direction::Request,
            0,
            vec![RewriteAction::ReplaceInHeader {
                name: "X-Test".to_owned(),
                pattern: "([".to_owned(),
                replacement: "x".to_owned(),
                is_regex: true,
            }],
        )];

        let error = apply_rewrite_rules(&rules, &mut message).expect_err("bad regex");
        assert!(matches!(error, ProxyError::InvalidRegex(_)));
    }
}
