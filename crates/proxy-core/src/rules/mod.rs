pub mod matcher;
pub mod mutator;

pub use matcher::{
    compile_condition_list, conditions_match, default_intercept_rules,
    evaluate_compiled_conditions, evaluate_intercept_rules, evaluate_response_intercept_rules,
    extract_primary_mime_type, matching_intercept_rule_ids, validate_condition,
    validate_intercept_rule, CompiledCondition, MatchContext,
};
pub use mutator::{
    apply_rewrite_rules, apply_rewrite_rules_to_traffic, remove_json_pointer, set_json_pointer,
    validate_rewrite_action, validate_rewrite_rule, JsonPointer, MutableHttpMessage,
    RewriteOutcome, MAX_RULE_BODY_DECODE_BYTES,
};

use crate::error::ProxyError;
use crate::types::{
    Direction, InterceptRule, RewriteRule, RuleTestInput, RuleTestMessage, RuleTestResult,
};

pub fn test_rule_match(
    input: &RuleTestInput,
    intercept_rules: &[InterceptRule],
    rewrite_rules: &[RewriteRule],
) -> Result<RuleTestResult, ProxyError> {
    let context = MatchContext::from_url(
        input.direction,
        &input.method,
        &input.url,
        input.status,
        &input.headers,
        input.body_text.as_deref(),
    )?;

    let mut matched_intercept_rule_ids = matching_intercept_rule_ids(intercept_rules, &context);
    let intercept_matched = match input.direction {
        Direction::Request => evaluate_intercept_rules(intercept_rules, &context),
        Direction::Response => {
            // The tester only knows the address of the request behind this response.
            let request_context = MatchContext::from_url(
                Direction::Request,
                &input.method,
                &input.url,
                None,
                &[],
                None,
            )?;
            if matched_intercept_rule_ids.is_empty() {
                matched_intercept_rule_ids =
                    matching_intercept_rule_ids(intercept_rules, &request_context);
            }
            let request_passes_rules = evaluate_intercept_rules(intercept_rules, &request_context);
            evaluate_response_intercept_rules(intercept_rules, &context, request_passes_rules)
        }
    };

    let mut message = MutableHttpMessage {
        direction: input.direction,
        method: input.method.clone(),
        url: input.url.clone(),
        status: input.status,
        headers: input.headers.clone(),
        body: match &input.body_text {
            Some(text) => text.as_bytes().to_vec(),
            None => Vec::new(),
        },
        mock_response: None,
    };

    let outcome = apply_rewrite_rules(rewrite_rules, &mut message)?;
    let output = RuleTestMessage {
        method: message.method.clone(),
        url: message.url.clone(),
        status: message.status,
        headers: message.headers.clone(),
        body_text: message.body_text(),
        mock_response: message.mock_response.clone(),
    };

    Ok(RuleTestResult {
        intercept_matched,
        matched_intercept_rule_ids,
        matched_rewrite_rule_ids: outcome.matched_rule_ids,
        modified: outcome.modified,
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        Combinator, Condition, ConditionField, Direction, HttpHeader, InterceptRule, JsonPatchOp,
        MatchMode, MockResponse, RewriteAction, RuleActionMode, RuleId, RuleTestInput,
    };

    fn header(name: &str, value: &str) -> HttpHeader {
        HttpHeader {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn test_rule_match_evaluates_intercepts_and_rewrites_together() {
        let input = RuleTestInput {
            direction: Direction::Request,
            method: "POST".to_owned(),
            url: "https://api.example.com/v1/users?role=admin".to_owned(),
            status: None,
            headers: vec![header("Content-Type", "application/json")],
            body_text: Some("{\"name\":\"alice\"}".to_owned()),
        };

        let intercept_rules = vec![InterceptRule {
            id: RuleId("include-users".to_owned()),
            name: "Include users".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            action: RuleActionMode::Include,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: ConditionField::Path,
                header_name: None,
                match_mode: MatchMode::Contains,
                value: "/users".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
        }];

        let rewrite_rules = vec![RewriteRule {
            id: RuleId("rewrite".to_owned()),
            name: "Rewrite users".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: ConditionField::Method,
                header_name: None,
                match_mode: MatchMode::Exact,
                value: "POST".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
            actions: vec![
                RewriteAction::RewritePath {
                    pattern: "/v1/".to_owned(),
                    replacement: "/v2/".to_owned(),
                    is_regex: false,
                },
                RewriteAction::PatchJson {
                    pointer: "/name".to_owned(),
                    op: JsonPatchOp::Set,
                    value_json: Some("\"bob\"".to_owned()),
                },
                RewriteAction::AddHeader {
                    name: "X-Test".to_owned(),
                    value: "1".to_owned(),
                },
            ],
        }];

        let result =
            test_rule_match(&input, &intercept_rules, &rewrite_rules).expect("test rule match");
        assert!(result.intercept_matched);
        assert_eq!(
            result.matched_intercept_rule_ids,
            vec![RuleId("include-users".to_owned())]
        );
        assert_eq!(
            result.matched_rewrite_rule_ids,
            vec![RuleId("rewrite".to_owned())]
        );
        assert!(result.modified);
        assert_eq!(
            result.output.url,
            "https://api.example.com/v2/users?role=admin"
        );
        assert_eq!(
            result.output.body_text.as_deref(),
            Some("{\"name\":\"bob\"}")
        );
        assert!(result
            .output
            .headers
            .iter()
            .any(|value| value.name == "X-Test" && value.value == "1"));
    }

    #[test]
    fn test_rule_match_exposes_mock_response() {
        let input = RuleTestInput {
            direction: Direction::Request,
            method: "GET".to_owned(),
            url: "https://example.com/api".to_owned(),
            status: None,
            headers: Vec::new(),
            body_text: None,
        };
        let rewrite_rules = vec![RewriteRule {
            id: RuleId("mock".to_owned()),
            name: "Mock".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: Vec::new(),
            actions: vec![RewriteAction::MockResponse {
                status: 202,
                headers: vec![header("Content-Type", "text/plain")],
                body: "queued".to_owned(),
            }],
        }];

        let result = test_rule_match(&input, &[], &rewrite_rules).expect("mock match");
        assert_eq!(
            result.output.mock_response,
            Some(MockResponse {
                status: 202,
                headers: vec![header("Content-Type", "text/plain")],
                body: "queued".to_owned(),
            })
        );
    }

    #[test]
    fn test_rule_match_handles_response_status_rewrite() {
        let input = RuleTestInput {
            direction: Direction::Response,
            method: "GET".to_owned(),
            url: "https://example.com/api".to_owned(),
            status: Some(200),
            headers: Vec::new(),
            body_text: Some("hello".to_owned()),
        };
        let rewrite_rules = vec![RewriteRule {
            id: RuleId("status".to_owned()),
            name: "Set status".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Response,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: Vec::new(),
            actions: vec![RewriteAction::SetStatus { code: 503 }],
        }];

        let result = test_rule_match(&input, &[], &rewrite_rules).expect("response rewrite");
        assert_eq!(result.output.status, Some(503));
        assert!(result.modified);
    }

    #[test]
    fn test_rule_match_propagates_invalid_url_and_invalid_regex() {
        let bad_url = RuleTestInput {
            direction: Direction::Request,
            method: "GET".to_owned(),
            url: "not a url".to_owned(),
            status: None,
            headers: Vec::new(),
            body_text: None,
        };
        let error = test_rule_match(&bad_url, &[], &[]).expect_err("bad url");
        assert!(matches!(error, ProxyError::Validation(_)));

        let input = RuleTestInput {
            direction: Direction::Request,
            method: "GET".to_owned(),
            url: "https://example.com/".to_owned(),
            status: None,
            headers: Vec::new(),
            body_text: None,
        };
        let bad_rule = RewriteRule {
            id: RuleId("bad".to_owned()),
            name: "bad".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            stop_on_match: false,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: ConditionField::Path,
                header_name: None,
                match_mode: MatchMode::Regex,
                value: "([".to_owned(),
                case_sensitive: true,
                negate: false,
            }],
            actions: Vec::new(),
        };
        let error = test_rule_match(&input, &[], &[bad_rule]).expect_err("bad regex");
        assert!(matches!(error, ProxyError::InvalidRegex(_)));
    }

    #[test]
    fn a_response_is_tested_against_the_rules_for_its_request() {
        let rule = InterceptRule {
            id: RuleId("one-host".to_owned()),
            name: "One host".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            action: RuleActionMode::Include,
            combinator: Combinator::All,
            conditions: vec![Condition {
                field: ConditionField::Host,
                header_name: None,
                match_mode: MatchMode::Exact,
                value: "api.example.com".to_owned(),
                case_sensitive: false,
                negate: false,
            }],
        };
        for (url, is_paused) in [
            ("https://api.example.com/", true),
            ("https://other.example.com/", false),
        ] {
            let input = RuleTestInput {
                direction: Direction::Response,
                method: "GET".to_owned(),
                url: url.to_owned(),
                status: Some(200),
                headers: Vec::new(),
                body_text: None,
            };
            let result = test_rule_match(&input, std::slice::from_ref(&rule), &[]).expect("test");
            assert_eq!(result.intercept_matched, is_paused, "{url}");
            assert_eq!(
                result.matched_intercept_rule_ids.contains(&rule.id),
                is_paused
            );
        }
    }
}
