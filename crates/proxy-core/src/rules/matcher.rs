use globset::{GlobBuilder, GlobMatcher};
use regex::{Regex, RegexBuilder};

use crate::error::ProxyError;
use crate::types::{
    Combinator, Condition, ConditionField, Direction, HttpHeader, InterceptRule, MatchMode,
    RuleActionMode, RuleId,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchContext {
    pub direction: Direction,
    pub host: String,
    pub path: String,
    pub query: Option<String>,
    pub method: String,
    pub status: Option<u16>,
    pub headers: Vec<HttpHeader>,
    pub body_text: Option<String>,
}

impl MatchContext {
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        direction: Direction,
        method: &str,
        host: &str,
        path: &str,
        query: Option<&str>,
        status: Option<u16>,
        headers: &[HttpHeader],
        body_text: Option<&str>,
    ) -> Self {
        Self {
            direction,
            host: host.to_owned(),
            path: path.to_owned(),
            query: query.map(str::to_owned),
            method: method.to_owned(),
            status,
            headers: headers.to_vec(),
            body_text: body_text.map(str::to_owned),
        }
    }

    pub fn from_url(
        direction: Direction,
        method: &str,
        url: &str,
        status: Option<u16>,
        headers: &[HttpHeader],
        body_text: Option<&str>,
    ) -> Result<Self, ProxyError> {
        let parsed_url = url::Url::parse(url)
            .map_err(|error| ProxyError::Validation(format!("invalid URL '{url}': {error}")))?;

        let host = parsed_url.host_str().unwrap_or_default();
        let query = parsed_url.query().filter(|value| !value.is_empty());

        Ok(Self::from_parts(
            direction,
            method,
            host,
            parsed_url.path(),
            query,
            status,
            headers,
            body_text,
        ))
    }
}

#[derive(Debug, Clone)]
pub struct CompiledCondition {
    field: ConditionField,
    header_name: Option<String>,
    negate: bool,
    value_matcher: ValueMatcher,
}

#[derive(Debug, Clone)]
enum ValueMatcher {
    Exact {
        needle: String,
        case_sensitive: bool,
    },
    Contains {
        needle: String,
        case_sensitive: bool,
    },
    Glob(GlobMatcher),
    Regex(Regex),
}

impl ValueMatcher {
    fn is_match(&self, candidate: &str) -> bool {
        match self {
            Self::Exact {
                needle,
                case_sensitive,
            } => {
                if *case_sensitive {
                    candidate == needle
                } else {
                    candidate.to_lowercase() == *needle
                }
            }
            Self::Contains {
                needle,
                case_sensitive,
            } => {
                if *case_sensitive {
                    candidate.contains(needle.as_str())
                } else {
                    candidate.to_lowercase().contains(needle.as_str())
                }
            }
            Self::Glob(matcher) => matcher.is_match(candidate),
            Self::Regex(regex) => regex.is_match(candidate),
        }
    }
}

impl CompiledCondition {
    pub fn compile(condition: &Condition) -> Result<Self, ProxyError> {
        let header_name = match condition.field {
            ConditionField::Header => {
                let name = match condition.header_name.as_deref() {
                    Some(value) => value.trim(),
                    None => "",
                };
                if name.is_empty() {
                    return Err(ProxyError::InvalidRule(
                        "header condition requires headerName".to_owned(),
                    ));
                }

                Some(name.to_owned())
            }
            ConditionField::Host
            | ConditionField::Path
            | ConditionField::Method
            | ConditionField::Query
            | ConditionField::Body
            | ConditionField::StatusCode
            | ConditionField::ContentType => None,
        };

        let value_matcher = match condition.match_mode {
            MatchMode::Exact => {
                let needle = if condition.case_sensitive {
                    condition.value.clone()
                } else {
                    condition.value.to_lowercase()
                };
                ValueMatcher::Exact {
                    needle,
                    case_sensitive: condition.case_sensitive,
                }
            }
            MatchMode::Contains => {
                let needle = if condition.case_sensitive {
                    condition.value.clone()
                } else {
                    condition.value.to_lowercase()
                };
                ValueMatcher::Contains {
                    needle,
                    case_sensitive: condition.case_sensitive,
                }
            }
            MatchMode::Glob => {
                let glob = GlobBuilder::new(&condition.value)
                    .case_insensitive(!condition.case_sensitive)
                    .build()
                    .map_err(|error| {
                        ProxyError::InvalidRule(format!(
                            "invalid glob pattern '{}': {error}",
                            condition.value
                        ))
                    })?;
                ValueMatcher::Glob(glob.compile_matcher())
            }
            MatchMode::Regex => {
                let regex = RegexBuilder::new(&condition.value)
                    .case_insensitive(!condition.case_sensitive)
                    .build()
                    .map_err(|error| {
                        ProxyError::InvalidRegex(format!(
                            "invalid regex '{}': {error}",
                            condition.value
                        ))
                    })?;
                ValueMatcher::Regex(regex)
            }
        };

        Ok(Self {
            field: condition.field,
            header_name,
            negate: condition.negate,
            value_matcher,
        })
    }

    pub fn matches(&self, context: &MatchContext) -> bool {
        let matched = self.matches_unnegated(context);
        if self.negate {
            !matched
        } else {
            matched
        }
    }

    fn matches_unnegated(&self, context: &MatchContext) -> bool {
        match self.field {
            ConditionField::Host => self.value_matcher.is_match(&context.host),
            ConditionField::Path => self.value_matcher.is_match(&context.path),
            ConditionField::Method => self.value_matcher.is_match(&context.method),
            ConditionField::Query => match context.query.as_deref() {
                Some(query) => self.value_matcher.is_match(query),
                None => false,
            },
            ConditionField::Header => self.matches_header(context),
            ConditionField::Body => match context.body_text.as_deref() {
                Some(body_text) => self.value_matcher.is_match(body_text),
                None => false,
            },
            ConditionField::StatusCode => match context.status {
                Some(status) => self.value_matcher.is_match(&status.to_string()),
                None => false,
            },
            ConditionField::ContentType => match extract_primary_mime_type(&context.headers) {
                Some(content_type) => self.value_matcher.is_match(&content_type),
                None => false,
            },
        }
    }

    fn matches_header(&self, context: &MatchContext) -> bool {
        let Some(header_name) = self.header_name.as_deref() else {
            return false;
        };

        context
            .headers
            .iter()
            .filter(|header| header.name.eq_ignore_ascii_case(header_name))
            .any(|header| self.value_matcher.is_match(&header.value))
    }
}

pub fn extract_primary_mime_type(headers: &[HttpHeader]) -> Option<String> {
    let header = headers
        .iter()
        .find(|header| header.name.eq_ignore_ascii_case("content-type"))?;

    let media_type = header.value.split(';').next()?.trim();
    if media_type.is_empty() {
        return None;
    }

    Some(media_type.to_owned())
}

pub fn validate_condition(condition: &Condition) -> Result<(), ProxyError> {
    CompiledCondition::compile(condition).map(|_| ())
}

pub fn validate_intercept_rule(rule: &InterceptRule) -> Result<(), ProxyError> {
    if rule.name.trim().is_empty() {
        return Err(ProxyError::InvalidRule(
            "rule name must not be empty".to_owned(),
        ));
    }

    for condition in &rule.conditions {
        validate_condition(condition)?;
    }

    Ok(())
}

pub fn compile_condition_list(
    conditions: &[Condition],
) -> Result<Vec<CompiledCondition>, ProxyError> {
    conditions.iter().map(CompiledCondition::compile).collect()
}

pub fn evaluate_compiled_conditions(
    combinator: Combinator,
    compiled_conditions: &[CompiledCondition],
    context: &MatchContext,
) -> bool {
    match combinator {
        Combinator::All => compiled_conditions
            .iter()
            .all(|condition| condition.matches(context)),
        Combinator::Any => compiled_conditions
            .iter()
            .any(|condition| condition.matches(context)),
    }
}

pub fn conditions_match(
    combinator: Combinator,
    conditions: &[Condition],
    context: &MatchContext,
) -> Result<bool, ProxyError> {
    let compiled_conditions = compile_condition_list(conditions)?;
    Ok(evaluate_compiled_conditions(
        combinator,
        &compiled_conditions,
        context,
    ))
}

pub fn evaluate_intercept_rules(rules: &[InterceptRule], context: &MatchContext) -> bool {
    decide_by_direction_rules(rules, context).unwrap_or(true)
}

/// Without a rule of its own, a response follows its request. A rule for one site must not leave
/// the responses of every other site pausing.
pub fn evaluate_response_intercept_rules(
    rules: &[InterceptRule],
    response_context: &MatchContext,
    request_passes_rules: bool,
) -> bool {
    decide_by_direction_rules(rules, response_context).unwrap_or(request_passes_rules)
}

/// `None` when no rule for this direction has a say.
fn decide_by_direction_rules(rules: &[InterceptRule], context: &MatchContext) -> Option<bool> {
    let mut directional_rules: Vec<&InterceptRule> = rules
        .iter()
        .filter(|rule| rule.enabled && rule.direction == context.direction)
        .collect();
    directional_rules.sort_by_key(|rule| rule.sort_order);

    let mut has_included_rule = false;
    let mut included_rule_matched = false;

    for rule in directional_rules {
        let matched = match conditions_match(rule.combinator, &rule.conditions, context) {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    rule_id = %rule.id,
                    error = %error,
                    "skipping intercept rule with invalid conditions"
                );
                false
            }
        };

        match rule.action {
            RuleActionMode::Exclude => {
                if matched {
                    return Some(false);
                }
            }
            RuleActionMode::Include => {
                has_included_rule = true;
                if matched {
                    included_rule_matched = true;
                }
            }
        }
    }

    has_included_rule.then_some(included_rule_matched)
}

pub fn matching_intercept_rule_ids(rules: &[InterceptRule], context: &MatchContext) -> Vec<RuleId> {
    let mut directional_rules: Vec<&InterceptRule> = rules
        .iter()
        .filter(|rule| rule.enabled && rule.direction == context.direction)
        .collect();
    directional_rules.sort_by_key(|rule| rule.sort_order);

    let mut matched_rule_ids = Vec::new();
    for rule in directional_rules {
        let matched = match conditions_match(rule.combinator, &rule.conditions, context) {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!(
                    rule_id = %rule.id,
                    error = %error,
                    "skipping intercept rule with invalid conditions"
                );
                false
            }
        };

        if matched {
            matched_rule_ids.push(rule.id.clone());
        }
    }

    matched_rule_ids
}

pub fn default_intercept_rules() -> Vec<InterceptRule> {
    const STATIC_ASSET_GLOB: &str = "*.{png,jpg,jpeg,gif,webp,svg,ico,woff,woff2,css,mp4,webm}";

    let static_asset_condition = Condition {
        field: ConditionField::Path,
        header_name: None,
        match_mode: MatchMode::Glob,
        value: STATIC_ASSET_GLOB.to_owned(),
        case_sensitive: false,
        negate: false,
    };

    vec![
        InterceptRule {
            id: RuleId("default-static-assets-request".to_owned()),
            name: "Exclude static assets (request)".to_owned(),
            enabled: true,
            sort_order: 0,
            direction: Direction::Request,
            action: RuleActionMode::Exclude,
            combinator: Combinator::Any,
            conditions: vec![static_asset_condition.clone()],
        },
        InterceptRule {
            id: RuleId("default-static-assets-response".to_owned()),
            name: "Exclude static assets (response)".to_owned(),
            enabled: true,
            sort_order: 1,
            direction: Direction::Response,
            action: RuleActionMode::Exclude,
            combinator: Combinator::Any,
            conditions: vec![static_asset_condition],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::RuleId;

    fn header(name: &str, value: &str) -> HttpHeader {
        HttpHeader {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    fn sample_context() -> MatchContext {
        MatchContext::from_parts(
            Direction::Request,
            "POST",
            "api.example.com",
            "/v1/users/42",
            Some("role=admin&active=true"),
            Some(201),
            &[
                header("Content-Type", "application/json; charset=utf-8"),
                header("X-Trace-Id", "abc-123"),
                header("X-Tag", "first"),
                header("X-Tag", "second-value"),
            ],
            Some("{\"name\":\"Alice\",\"role\":\"admin\"}"),
        )
    }

    fn condition(
        field: ConditionField,
        match_mode: MatchMode,
        value: &str,
        case_sensitive: bool,
    ) -> Condition {
        Condition {
            field,
            header_name: None,
            match_mode,
            value: value.to_owned(),
            case_sensitive,
            negate: false,
        }
    }

    fn intercept_rule(
        id: &str,
        direction: Direction,
        action: RuleActionMode,
        combinator: Combinator,
        sort_order: i32,
        conditions: Vec<Condition>,
    ) -> InterceptRule {
        InterceptRule {
            id: RuleId(id.to_owned()),
            name: id.to_owned(),
            enabled: true,
            sort_order,
            direction,
            action,
            combinator,
            conditions,
        }
    }

    #[test]
    fn exact_matching_respects_case_sensitivity() {
        let context = sample_context();

        let host_insensitive = condition(
            ConditionField::Host,
            MatchMode::Exact,
            "API.EXAMPLE.COM",
            false,
        );
        assert!(CompiledCondition::compile(&host_insensitive)
            .expect("compile")
            .matches(&context));

        let host_sensitive = condition(
            ConditionField::Host,
            MatchMode::Exact,
            "API.EXAMPLE.COM",
            true,
        );
        assert!(!CompiledCondition::compile(&host_sensitive)
            .expect("compile")
            .matches(&context));

        let method = condition(ConditionField::Method, MatchMode::Exact, "POST", true);
        assert!(CompiledCondition::compile(&method)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn contains_matching_works_across_fields() {
        let context = sample_context();

        let path = condition(ConditionField::Path, MatchMode::Contains, "/USERS/", false);
        assert!(CompiledCondition::compile(&path)
            .expect("compile")
            .matches(&context));

        let query = condition(
            ConditionField::Query,
            MatchMode::Contains,
            "active=TRUE",
            false,
        );
        assert!(CompiledCondition::compile(&query)
            .expect("compile")
            .matches(&context));

        let body = condition(ConditionField::Body, MatchMode::Contains, "alice", false);
        assert!(CompiledCondition::compile(&body)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn glob_matching_supports_wildcards_and_braces() {
        let context = MatchContext::from_parts(
            Direction::Request,
            "GET",
            "cdn.example.com",
            "/assets/images/hero.PNG",
            None,
            Some(200),
            &[],
            None,
        );

        let brace_glob = condition(
            ConditionField::Path,
            MatchMode::Glob,
            "*.{png,jpg,webp}",
            false,
        );
        assert!(CompiledCondition::compile(&brace_glob)
            .expect("compile")
            .matches(&context));

        let case_sensitive_glob = condition(ConditionField::Path, MatchMode::Glob, "*.png", true);
        assert!(!CompiledCondition::compile(&case_sensitive_glob)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn regex_matching_supports_case_insensitive_flag() {
        let context = sample_context();

        let insensitive = condition(
            ConditionField::Path,
            MatchMode::Regex,
            r"^/v1/users/\d+$",
            false,
        );
        assert!(CompiledCondition::compile(&insensitive)
            .expect("compile")
            .matches(&context));

        let sensitive = condition(
            ConditionField::Path,
            MatchMode::Regex,
            r"^/V1/USERS/\d+$",
            true,
        );
        assert!(!CompiledCondition::compile(&sensitive)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn header_condition_matches_any_value_case_insensitively_on_name() {
        let context = sample_context();

        let mut trace = condition(ConditionField::Header, MatchMode::Exact, "abc-123", true);
        trace.header_name = Some("x-trace-id".to_owned());
        assert!(CompiledCondition::compile(&trace)
            .expect("compile")
            .matches(&context));

        let mut second_tag = condition(ConditionField::Header, MatchMode::Contains, "second", true);
        second_tag.header_name = Some("X-Tag".to_owned());
        assert!(CompiledCondition::compile(&second_tag)
            .expect("compile")
            .matches(&context));

        let mut missing = condition(ConditionField::Header, MatchMode::Exact, "anything", true);
        missing.header_name = Some("X-Missing".to_owned());
        assert!(!CompiledCondition::compile(&missing)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn status_code_and_content_type_matching_work() {
        let context = sample_context();

        let status = condition(ConditionField::StatusCode, MatchMode::Exact, "201", true);
        assert!(CompiledCondition::compile(&status)
            .expect("compile")
            .matches(&context));

        let status_glob = condition(ConditionField::StatusCode, MatchMode::Glob, "2*", true);
        assert!(CompiledCondition::compile(&status_glob)
            .expect("compile")
            .matches(&context));

        let content_type = condition(
            ConditionField::ContentType,
            MatchMode::Exact,
            "application/json",
            true,
        );
        assert!(CompiledCondition::compile(&content_type)
            .expect("compile")
            .matches(&context));

        let wrong_content_type = condition(
            ConditionField::ContentType,
            MatchMode::Exact,
            "text/html",
            true,
        );
        assert!(!CompiledCondition::compile(&wrong_content_type)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn negate_flips_match_and_handles_missing_values() {
        let context = MatchContext::from_parts(
            Direction::Request,
            "GET",
            "example.com",
            "/",
            None,
            None,
            &[],
            None,
        );

        let mut missing_query = condition(ConditionField::Query, MatchMode::Contains, "foo", false);
        assert!(!CompiledCondition::compile(&missing_query)
            .expect("compile")
            .matches(&context));

        missing_query.negate = true;
        assert!(CompiledCondition::compile(&missing_query)
            .expect("compile")
            .matches(&context));

        let mut missing_body = condition(ConditionField::Body, MatchMode::Contains, "x", false);
        missing_body.negate = true;
        assert!(CompiledCondition::compile(&missing_body)
            .expect("compile")
            .matches(&context));
    }

    #[test]
    fn combinators_all_and_any_have_expected_vacuous_results() {
        let context = sample_context();

        let host_match = condition(
            ConditionField::Host,
            MatchMode::Exact,
            "api.example.com",
            true,
        );
        let non_matching = condition(ConditionField::Path, MatchMode::Exact, "/nope", true);

        assert!(!conditions_match(
            Combinator::All,
            &[host_match.clone(), non_matching.clone()],
            &context
        )
        .expect("evaluate"));

        assert!(conditions_match(
            Combinator::All,
            &[
                host_match.clone(),
                condition(ConditionField::Method, MatchMode::Exact, "POST", true)
            ],
            &context
        )
        .expect("evaluate"));
        assert!(!conditions_match(
            Combinator::All,
            &[host_match.clone(), non_matching.clone()],
            &context
        )
        .expect("evaluate"));
        assert!(
            conditions_match(Combinator::Any, &[host_match, non_matching], &context)
                .expect("evaluate")
        );

        assert!(conditions_match(Combinator::All, &[], &context).expect("evaluate"));
        assert!(!conditions_match(Combinator::Any, &[], &context).expect("evaluate"));
    }

    #[test]
    fn evaluate_intercept_rules_defaults_to_intercept_when_no_include_rules_exist() {
        let context = sample_context();
        assert!(evaluate_intercept_rules(&[], &context));

        let disabled_include = InterceptRule {
            enabled: false,
            ..intercept_rule(
                "disabled",
                Direction::Request,
                RuleActionMode::Include,
                Combinator::All,
                0,
                vec![],
            )
        };
        assert!(evaluate_intercept_rules(&[disabled_include], &context));
    }

    #[test]
    fn evaluate_intercept_rules_include_requires_a_match_when_present() {
        let context = sample_context();
        let matching_include = intercept_rule(
            "include-api",
            Direction::Request,
            RuleActionMode::Include,
            Combinator::All,
            0,
            vec![condition(
                ConditionField::Host,
                MatchMode::Exact,
                "api.example.com",
                true,
            )],
        );
        let non_matching_include = intercept_rule(
            "include-other",
            Direction::Request,
            RuleActionMode::Include,
            Combinator::All,
            1,
            vec![condition(
                ConditionField::Host,
                MatchMode::Exact,
                "other.example.com",
                true,
            )],
        );

        assert!(evaluate_intercept_rules(
            &[matching_include, non_matching_include.clone()],
            &context
        ));
        assert!(!evaluate_intercept_rules(&[non_matching_include], &context));
    }

    #[test]
    fn evaluate_intercept_rules_exclude_always_wins_over_include() {
        let context = sample_context();
        let include_first = intercept_rule(
            "include-api",
            Direction::Request,
            RuleActionMode::Include,
            Combinator::All,
            0,
            vec![condition(
                ConditionField::Host,
                MatchMode::Exact,
                "api.example.com",
                true,
            )],
        );
        let exclude_later = intercept_rule(
            "exclude-users",
            Direction::Request,
            RuleActionMode::Exclude,
            Combinator::All,
            100,
            vec![condition(
                ConditionField::Path,
                MatchMode::Contains,
                "/users/",
                true,
            )],
        );

        assert!(!evaluate_intercept_rules(
            &[include_first.clone(), exclude_later],
            &context
        ));
        assert!(evaluate_intercept_rules(&[include_first], &context));
    }

    #[test]
    fn evaluate_intercept_rules_filters_by_direction() {
        let request_context = sample_context();
        let response_only = intercept_rule(
            "response-include",
            Direction::Response,
            RuleActionMode::Include,
            Combinator::All,
            0,
            vec![],
        );

        assert!(evaluate_intercept_rules(&[response_only], &request_context));
    }

    #[test]
    fn responses_follow_their_request_unless_a_response_rule_decides() {
        let response_context = MatchContext {
            direction: Direction::Response,
            ..sample_context()
        };
        let rule = |direction, action, path: &str| {
            let path_matches = condition(ConditionField::Path, MatchMode::Contains, path, true);
            let conditions = vec![path_matches];
            intercept_rule("rule", direction, action, Combinator::All, 0, conditions)
        };
        use Direction::{Request, Response};
        use RuleActionMode::{Exclude, Include};

        for (rules, request_passes, expected) in [
            (vec![], true, true),
            (vec![], false, false),
            (vec![rule(Request, Include, "/users/")], false, false),
            (vec![rule(Response, Exclude, "/nope")], false, false),
            (vec![rule(Response, Exclude, "/users/")], true, false),
            (vec![rule(Response, Include, "/users/")], false, true),
            (vec![rule(Response, Include, "/nope")], true, false),
        ] {
            assert_eq!(
                evaluate_response_intercept_rules(&rules, &response_context, request_passes),
                expected,
                "{rules:?} with request {request_passes}"
            );
        }
    }

    #[test]
    fn default_intercept_rules_exclude_static_assets_in_both_directions() {
        let rules = default_intercept_rules();
        assert_eq!(rules.len(), 2);

        for direction in [Direction::Request, Direction::Response] {
            let static_context = MatchContext::from_parts(
                direction,
                "GET",
                "cdn.example.com",
                "/assets/app.BUNDLE.css",
                None,
                Some(200),
                &[],
                None,
            );
            assert!(!evaluate_intercept_rules(&rules, &static_context));

            let api_context = MatchContext::from_parts(
                direction,
                "GET",
                "api.example.com",
                "/v1/orders",
                Some("page=2"),
                Some(200),
                &[],
                None,
            );
            assert!(evaluate_intercept_rules(&rules, &api_context));
        }
    }

    #[test]
    fn invalid_regex_and_missing_header_name_fail_validation() {
        let bad_regex = condition(ConditionField::Host, MatchMode::Regex, "([a-z", false);
        let error = CompiledCondition::compile(&bad_regex).expect_err("bad regex");
        assert!(matches!(error, ProxyError::InvalidRegex(_)));

        let mut missing_header = condition(ConditionField::Header, MatchMode::Exact, "x", true);
        missing_header.header_name = Some("   ".to_owned());
        let error = CompiledCondition::compile(&missing_header).expect_err("missing header");
        assert!(matches!(error, ProxyError::InvalidRule(_)));
    }

    #[test]
    fn validate_intercept_rule_checks_name_and_conditions() {
        let invalid_name = InterceptRule {
            name: "  ".to_owned(),
            ..intercept_rule(
                "rule",
                Direction::Request,
                RuleActionMode::Include,
                Combinator::All,
                0,
                vec![],
            )
        };
        assert!(matches!(
            validate_intercept_rule(&invalid_name),
            Err(ProxyError::InvalidRule(_))
        ));

        let valid = intercept_rule(
            "rule",
            Direction::Request,
            RuleActionMode::Include,
            Combinator::All,
            0,
            vec![condition(
                ConditionField::Host,
                MatchMode::Glob,
                "*.example.com",
                false,
            )],
        );
        assert!(validate_intercept_rule(&valid).is_ok());
    }

    #[test]
    fn matching_intercept_rule_ids_returns_sorted_matches() {
        let context = sample_context();
        let later = intercept_rule(
            "later",
            Direction::Request,
            RuleActionMode::Include,
            Combinator::All,
            5,
            vec![condition(
                ConditionField::Method,
                MatchMode::Exact,
                "POST",
                true,
            )],
        );
        let earlier = intercept_rule(
            "earlier",
            Direction::Request,
            RuleActionMode::Exclude,
            Combinator::All,
            1,
            vec![condition(
                ConditionField::Host,
                MatchMode::Contains,
                "example",
                true,
            )],
        );

        let matched = matching_intercept_rule_ids(&[later, earlier], &context);
        assert_eq!(
            matched,
            vec![RuleId("earlier".to_owned()), RuleId("later".to_owned())]
        );
    }

    #[test]
    fn match_context_from_url_parses_host_path_and_query() {
        let context = MatchContext::from_url(
            Direction::Request,
            "GET",
            "https://api.example.com:8443/v2/items?limit=10",
            None,
            &[],
            None,
        )
        .expect("parse url");

        assert_eq!(context.host, "api.example.com");
        assert_eq!(context.path, "/v2/items");
        assert_eq!(context.query.as_deref(), Some("limit=10"));
    }
}
