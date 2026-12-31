import { useEffect, useRef, useState, type ReactElement } from "react";
import { CodeEditor } from "../../components/http/CodeEditor";
import { HeadersTable } from "../../components/http/HeadersTable";
import { FormGroup, FormRow } from "../../components/layout/FormGroup";
import { Button } from "../../components/primitives/Button";
import { classNames } from "../../components/primitives/classNames";
import { Icon } from "../../components/primitives/Icon";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../../components/primitives/SegmentedControl";
import { TextField } from "../../components/primitives/TextField";
import type {
  Direction,
  HttpHeader,
  InterceptRule,
  RewriteRule,
  RuleId,
  RuleTestResult,
} from "../../domain/types";
import { testRuleMatch } from "../../ipc/rules";
import "./RuleTester.css";

export interface RuleTesterProps {
  readonly interceptRules: readonly InterceptRule[];
  readonly rewriteRules: readonly RewriteRule[];
  readonly onError: (message: string) => void;
}

type NamedRule = Pick<InterceptRule | RewriteRule, "id" | "name">;

const DIRECTION_OPTIONS: readonly SegmentedControlOption<Direction>[] = [
  { value: "request", label: "Request" },
  { value: "response", label: "Response" },
];

const INITIAL_HEADERS: readonly HttpHeader[] = [
  { name: "Content-Type", value: "application/json" },
];

function formatMatchedRuleNames(
  rules: readonly NamedRule[],
  matchedRuleIds: readonly RuleId[],
): string {
  const matchedNames = matchedRuleIds.map((ruleId) => {
    const matchedRule = rules.find((rule) => rule.id === ruleId);
    if (matchedRule === undefined || matchedRule.name.length === 0) {
      return "Untitled";
    }
    return matchedRule.name;
  });
  return matchedNames.length > 0 ? matchedNames.join(", ") : "None";
}

/** Without a rule that decides, intercept pauses everything. */
function formatPausingRuleNames(
  rules: readonly InterceptRule[],
  matchedRuleIds: readonly RuleId[],
): string {
  return matchedRuleIds.length > 0 ? formatMatchedRuleNames(rules, matchedRuleIds) : "Default";
}

interface RuleTestResultViewProps {
  readonly result: RuleTestResult;
  readonly interceptRules: readonly InterceptRule[];
  readonly rewriteRules: readonly RewriteRule[];
}

function RuleTestResultView({
  result,
  interceptRules,
  rewriteRules,
}: RuleTestResultViewProps): ReactElement {
  const output = result.output;
  const mockResponse = output.mockResponse;
  const resultHeaders = mockResponse !== null ? mockResponse.headers : output.headers;
  const resultBody = mockResponse !== null ? mockResponse.body : output.bodyText ?? "";
  const resultStatus = mockResponse !== null ? mockResponse.status : output.status;

  let outcomeLabel = "Unchanged";
  if (mockResponse !== null) {
    outcomeLabel = "Mocked";
  } else if (result.modified) {
    outcomeLabel = "Modified";
  }

  return (
    <div className="rule-tester__result" role="status">
      <FormGroup>
        <FormRow label="Paused by">
          <span className="form-row__value">
            {result.interceptMatched
              ? formatPausingRuleNames(interceptRules, result.matchedInterceptRuleIds)
              : "None"}
          </span>
        </FormRow>
        <FormRow label="Rewritten by">
          <span className="form-row__value">
            {formatMatchedRuleNames(rewriteRules, result.matchedRewriteRuleIds)}
          </span>
        </FormRow>
        <FormRow label="Result">
          <span className="form-row__value tabular-nums">
            {resultStatus === null ? outcomeLabel : `${outcomeLabel}, ${resultStatus}`}
          </span>
        </FormRow>
      </FormGroup>

      <div className="rule-tester__output">
        <span className="rule-tester__output-url">{`${output.method} ${output.url}`}</span>
        <HeadersTable headers={resultHeaders} readOnly ariaLabel="Resulting headers" />
        {resultBody.length > 0 ? (
          <pre className="rule-tester__output-body">{resultBody}</pre>
        ) : null}
      </div>
    </div>
  );
}

export function RuleTester({
  interceptRules,
  rewriteRules,
  onError,
}: RuleTesterProps): ReactElement {
  const [expanded, setExpanded] = useState(false);
  const [direction, setDirection] = useState<Direction>("request");
  const [method, setMethod] = useState("GET");
  const [url, setUrl] = useState("");
  const [statusText, setStatusText] = useState("");
  const [headers, setHeaders] = useState<readonly HttpHeader[]>(INITIAL_HEADERS);
  const [bodyText, setBodyText] = useState("");
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<RuleTestResult | null>(null);

  const onErrorRef = useRef(onError);
  onErrorRef.current = onError;

  useEffect(() => {
    setError(null);
  }, [direction, method, url, statusText, headers, bodyText]);

  async function handleTest(): Promise<void> {
    const trimmedUrl = url.trim();
    if (trimmedUrl.length === 0) {
      setError("URL must not be empty");
      return;
    }

    let parsedStatus: number | null = null;
    const trimmedStatus = direction === "response" ? statusText.trim() : "";
    if (trimmedStatus.length > 0) {
      const status = Number.parseInt(trimmedStatus, 10);
      if (!Number.isInteger(status) || status < 100 || status > 599) {
        setError("Status code must be between 100 and 599");
        return;
      }
      parsedStatus = status;
    }

    const trimmedMethod = method.trim();

    setError(null);
    setRunning(true);

    const response = await testRuleMatch({
      direction,
      method: trimmedMethod.length > 0 ? trimmedMethod.toUpperCase() : "GET",
      url: trimmedUrl,
      status: parsedStatus,
      headers,
      bodyText: bodyText.length === 0 ? null : bodyText,
    });

    setRunning(false);

    if (!response.ok) {
      setError(response.error.message);
      onErrorRef.current(response.error.message);
      return;
    }

    setResult(response.value);
  }

  return (
    <footer className="rule-tester">
      <div className="rule-tester__bar">
        <button
          type="button"
          className="rule-tester__disclosure"
          aria-label={expanded ? "Collapse rule tester" : "Expand rule tester"}
          aria-expanded={expanded}
          onClick={() => setExpanded((current) => !current)}
        >
          <Icon
            name="chevronRight"
            className={classNames("rule-tester__chevron", expanded && "is-expanded")}
          />
          Test Rules
        </button>
        {expanded ? (
          <>
            <SegmentedControl<Direction>
              options={DIRECTION_OPTIONS}
              value={direction}
              onChange={setDirection}
              ariaLabel="Test direction"
            />
            <Button
              disabled={running}
              onClick={() => {
                void handleTest();
              }}
            >
              {running ? "Testing" : "Test"}
            </Button>
          </>
        ) : null}
      </div>

      {expanded ? (
        <div className="rule-tester__panel">
          <div className="rule-tester__request-row">
            <TextField
              value={method}
              placeholder="GET"
              aria-label="Test method"
              className="rule-tester__method"
              onChange={(event) => setMethod(event.currentTarget.value)}
            />
            <TextField
              value={url}
              placeholder="https://api.example.com/v1/users"
              aria-label="Test URL"
              onChange={(event) => setUrl(event.currentTarget.value)}
            />
            {direction === "response" ? (
              <TextField
                value={statusText}
                placeholder="Status"
                inputMode="numeric"
                aria-label="Test status code"
                className="rule-tester__status"
                onChange={(event) => setStatusText(event.currentTarget.value)}
              />
            ) : null}
          </div>

          <div className="rule-tester__split">
            <div className="rule-tester__well">
              <HeadersTable
                headers={headers}
                onChange={setHeaders}
                ariaLabel="Test headers"
              />
            </div>

            <div className="rule-tester__well">
              <CodeEditor
                value={bodyText}
                onChange={setBodyText}
                language="json"
                ariaLabel="Test body"
                placeholder="Body"
              />
            </div>
          </div>

          {error !== null ? (
            <p className="rule-tester__error" role="alert">
              {error}
            </p>
          ) : null}

          {result !== null ? (
            <RuleTestResultView
              result={result}
              interceptRules={interceptRules}
              rewriteRules={rewriteRules}
            />
          ) : null}
        </div>
      ) : null}
    </footer>
  );
}
