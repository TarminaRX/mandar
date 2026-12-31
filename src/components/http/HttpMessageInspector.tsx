import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import {
  computeSimpleLineDiff,
  findHeaderValue,
  formatByteSize,
  formatDurationMs,
  formatFlowUrl,
  formatRawHttpRequest,
  formatRawHttpResponse,
  parseRawHttpMessage,
  prettyFormatBody,
} from "../../domain/httpFormat";
import type {
  Direction,
  FlowMessageSnapshot,
  FlowSummary,
  HttpHeader,
  PendingIntercept,
} from "../../domain/types";
import { PaneHeader } from "../layout/PaneHeader";
import { useMotionBlur } from "../motion/useMotionBlur";
import { Button } from "../primitives/Button";
import { classNames } from "../primitives/classNames";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../primitives/SegmentedControl";
import { SelectMenu, type SelectMenuOption } from "../primitives/SelectMenu";
import { CodeEditor, type CodeLanguage } from "./CodeEditor";
import { HeadersTable } from "./HeadersTable";
import "./HttpMessageInspector.css";

export type InspectorTab = "raw" | "headers" | "body" | "diff";

export type InspectorSnapshotView = "original" | "modified";

export interface InspectorMessage {
  readonly protocol: string;
  readonly method: string | null;
  readonly url: string | null;
  readonly status: number | null;
  readonly statusText: string | null;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string | null;
  readonly bodyBase64: string;
  readonly isBinary: boolean;
  readonly sizeBytes: number;
}

function base64ByteLength(value: string): number {
  const paddingMatch = /=+$/.exec(value);
  const paddingLength = paddingMatch === null ? 0 : paddingMatch[0].length;
  return Math.max(0, Math.floor((value.length * 3) / 4) - paddingLength);
}

export function buildInspectorMessageFromPending(
  pending: PendingIntercept,
): InspectorMessage {
  const bodyText = pending.bodyText ?? "";
  return {
    protocol: pending.protocol,
    method: pending.direction === "request" ? pending.method : null,
    url: pending.direction === "request" ? pending.url : null,
    status: pending.direction === "response" ? pending.status : null,
    statusText: null,
    headers: pending.headers,
    bodyText: pending.bodyText,
    bodyBase64: pending.bodyBase64,
    isBinary: pending.isBinary,
    sizeBytes: pending.isBinary
      ? base64ByteLength(pending.bodyBase64)
      : new TextEncoder().encode(bodyText).length,
  };
}

export function buildInspectorMessageFromSnapshot(
  kind: Direction,
  summary: FlowSummary,
  snapshot: FlowMessageSnapshot,
): InspectorMessage {
  return {
    protocol: summary.protocol,
    method: kind === "request" ? summary.method : null,
    url: kind === "request" ? formatFlowUrl(summary) : null,
    status: kind === "response" ? summary.status : null,
    statusText: null,
    headers: snapshot.headers,
    bodyText: snapshot.bodyText,
    bodyBase64: snapshot.bodyBase64,
    isBinary: snapshot.isBinary,
    sizeBytes: snapshot.sizeBytes,
  };
}

export interface HttpMessageInspectorProps {
  readonly kind: Direction;
  readonly message: InspectorMessage;
  readonly originalMessage?: InspectorMessage | null;
  readonly modifiedMessage?: InspectorMessage | null;
  readonly mimeType?: string | null;
  readonly durationMs?: number | null;
  readonly byteSize?: number | null;
  readonly editable?: boolean;
  readonly bodyTruncated?: boolean;
  readonly onHeadersChange?: (headers: readonly HttpHeader[]) => void;
  readonly onBodyChange?: (body: string) => void;
  readonly className?: string;
}

const MESSAGE_SCROLLER_SELECTOR = ".cm-scroller, .headers-table__scroll, .http-diff";

const TAB_OPTIONS: readonly SegmentedControlOption<InspectorTab>[] = [
  { value: "raw", label: "Raw" },
  { value: "headers", label: "Headers" },
  { value: "body", label: "Body" },
  { value: "diff", label: "Diff" },
];

function buildRevisionOptions(
  messageTitle: string,
): readonly SelectMenuOption<InspectorSnapshotView>[] {
  return [
    { value: "original", label: `Original ${messageTitle}` },
    { value: "modified", label: `Modified ${messageTitle}` },
  ];
}

function areHeadersEqual(
  first: readonly HttpHeader[],
  second: readonly HttpHeader[],
): boolean {
  if (first.length !== second.length) {
    return false;
  }
  for (let index = 0; index < first.length; index += 1) {
    const firstHeader = first[index];
    const secondHeader = second[index];
    if (
      firstHeader === undefined ||
      secondHeader === undefined ||
      firstHeader.name !== secondHeader.name ||
      firstHeader.value !== secondHeader.value
    ) {
      return false;
    }
  }
  return true;
}

function resolveDisplayBody(message: InspectorMessage): string {
  if (message.isBinary) {
    return `[Binary body: ${formatByteSize(message.sizeBytes)}]`;
  }
  return message.bodyText ?? "";
}

function buildRawMessageText(message: InspectorMessage, kind: Direction): string {
  const bodyText = resolveDisplayBody(message);

  if (kind === "request") {
    return formatRawHttpRequest({
      method: message.method ?? "GET",
      url: message.url ?? "/",
      protocol: message.protocol,
      headers: message.headers,
      body: bodyText,
    });
  }

  return formatRawHttpResponse({
    protocol: message.protocol,
    status: message.status ?? 0,
    statusText: message.statusText ?? "",
    headers: message.headers,
    body: bodyText,
  });
}

function detectBodyLanguage(mimeType: string | null): CodeLanguage {
  if (mimeType === null) {
    return "text";
  }

  const mediaType = mimeType.toLowerCase();
  if (mediaType.includes("json")) {
    return "json";
  }
  if (mediaType.includes("html")) {
    return "html";
  }
  if (mediaType.includes("xml") || mediaType.includes("svg")) {
    return "xml";
  }
  if (mediaType.includes("css")) {
    return "css";
  }
  if (mediaType.includes("javascript") || mediaType.includes("ecmascript")) {
    return "javascript";
  }
  return "text";
}

export function HttpMessageInspector({
  kind,
  message,
  originalMessage,
  modifiedMessage,
  mimeType,
  durationMs,
  byteSize,
  editable = false,
  bodyTruncated = false,
  onHeadersChange,
  onBodyChange,
  className,
}: HttpMessageInspectorProps): ReactElement {
  const originalSnapshot = originalMessage ?? null;
  const modifiedSnapshot = modifiedMessage ?? null;
  const hasComparison = originalSnapshot !== null && modifiedSnapshot !== null;

  const [activeTab, setActiveTab] = useState<InspectorTab>("raw");
  const [snapshotView, setSnapshotView] = useState<InspectorSnapshotView>("original");
  const [prettyEnabled, setPrettyEnabled] = useState(false);

  useEffect(() => {
    if (!hasComparison && activeTab === "diff") {
      setActiveTab("raw");
    }
  }, [hasComparison, activeTab]);

  let activeMessage: InspectorMessage = message;
  if (originalSnapshot !== null && modifiedSnapshot !== null) {
    activeMessage = snapshotView === "modified" ? modifiedSnapshot : originalSnapshot;
  }

  const availableTabs = useMemo<readonly SegmentedControlOption<InspectorTab>[]>(() => {
    if (hasComparison) {
      return TAB_OPTIONS;
    }
    return TAB_OPTIONS.filter((option) => option.value !== "diff");
  }, [hasComparison]);

  const resolvedMimeType = useMemo<string | null>(() => {
    if (mimeType !== undefined && mimeType !== null) {
      return mimeType;
    }
    return findHeaderValue(activeMessage.headers, "content-type");
  }, [mimeType, activeMessage.headers]);

  const expectedRawText = useMemo(
    () => buildRawMessageText(activeMessage, kind),
    [activeMessage, kind],
  );

  const [rawDraft, setRawDraft] = useState<string>(expectedRawText);
  const [rawError, setRawError] = useState<string | null>(null);
  const skipRawSyncRef = useRef(false);

  useEffect(() => {
    if (skipRawSyncRef.current) {
      skipRawSyncRef.current = false;
      return;
    }
    setRawDraft(expectedRawText);
    setRawError(null);
  }, [expectedRawText]);

  const contentRef = useRef<HTMLDivElement | null>(null);
  const isReadOnly = !editable;
  // Runs after the editor's own effect, which has put the new message in by then.
  useEffect(() => {
    if (isReadOnly) {
      contentRef.current?.querySelector(MESSAGE_SCROLLER_SELECTOR)?.scrollTo(0, 0);
    }
  }, [message.headers, isReadOnly]);

  // Editing changes the headers too, and typing must stay sharp.
  useMotionBlur(contentRef, isReadOnly ? message.headers : null, "content");
  useMotionBlur(contentRef, `${activeTab}:${snapshotView}`, "content");

  const bodyText = activeMessage.bodyText ?? "";
  const bodyIsBinary = activeMessage.isBinary;
  const canEditHeaders = editable && onHeadersChange !== undefined;
  const canEditBody =
    editable && onBodyChange !== undefined && !bodyIsBinary && !bodyTruncated;
  const canEditRaw =
    editable &&
    !bodyIsBinary &&
    !bodyTruncated &&
    (onHeadersChange !== undefined || onBodyChange !== undefined);

  const formattedBody = useMemo(
    () => prettyFormatBody(bodyText, resolvedMimeType),
    [bodyText, resolvedMimeType],
  );

  const displayedBody = prettyEnabled && !bodyIsBinary ? formattedBody : bodyText;

  const diffLines = useMemo(() => {
    if (originalSnapshot === null || modifiedSnapshot === null) {
      return [];
    }
    const originalRaw = buildRawMessageText(originalSnapshot, kind);
    const modifiedRaw = buildRawMessageText(modifiedSnapshot, kind);
    return computeSimpleLineDiff(originalRaw, modifiedRaw);
  }, [originalSnapshot, modifiedSnapshot, kind]);

  const hasDiffChanges = diffLines.some((line) => line.kind !== "equal");

  function handleRawChange(nextRaw: string): void {
    setRawDraft(nextRaw);

    if (!canEditRaw) {
      return;
    }

    const parsedResult = parseRawHttpMessage(nextRaw);
    if (!parsedResult.ok) {
      setRawError(parsedResult.error);
      return;
    }

    setRawError(null);

    const parsedMessage = parsedResult.value;
    const headersChanged =
      !areHeadersEqual(activeMessage.headers, parsedMessage.headers) &&
      onHeadersChange !== undefined;
    const bodyChanged = parsedMessage.body !== bodyText && onBodyChange !== undefined;

    if (!headersChanged && !bodyChanged) {
      return;
    }

    skipRawSyncRef.current = true;

    if (headersChanged) {
      onHeadersChange(parsedMessage.headers);
    }
    if (bodyChanged) {
      onBodyChange(parsedMessage.body);
    }
  }

  function handleTogglePretty(): void {
    const nextPretty = !prettyEnabled;
    setPrettyEnabled(nextPretty);

    if (nextPretty && canEditBody && onBodyChange !== undefined && !bodyIsBinary) {
      const nextBody = prettyFormatBody(bodyText, resolvedMimeType);
      if (nextBody !== bodyText) {
        onBodyChange(nextBody);
      }
    }
  }

  const metadataParts: string[] = [];
  if (byteSize !== undefined && byteSize !== null) {
    metadataParts.push(formatByteSize(byteSize));
  }
  if (durationMs !== undefined && durationMs !== null) {
    metadataParts.push(formatDurationMs(durationMs));
  }

  const bodyMetaParts: string[] = [];
  if (bodyIsBinary) {
    bodyMetaParts.push("Binary body");
  } else if (resolvedMimeType !== null && resolvedMimeType.trim().length > 0) {
    bodyMetaParts.push(resolvedMimeType);
  } else {
    bodyMetaParts.push("No content type");
  }
  if (activeMessage.sizeBytes > 0) {
    bodyMetaParts.push(formatByteSize(activeMessage.sizeBytes));
  }
  if (bodyTruncated) {
    bodyMetaParts.push("cut off, read only");
  }

  const headerTitle = kind === "request" ? "Request" : "Response";
  const revisionOptions = buildRevisionOptions(headerTitle);
  const metadataText =
    metadataParts.length > 0 && !hasComparison ? metadataParts.join(", ") : undefined;

  return (
    <div
      className={classNames(
        "http-inspector",
        editable && "http-inspector--editable",
        className,
      )}
    >
      <PaneHeader
        className={classNames(
          "http-inspector__header",
          hasComparison && "http-inspector__header--comparison",
        )}
        title={
          hasComparison ? (
            <SelectMenu<InspectorSnapshotView>
              options={revisionOptions}
              value={snapshotView}
              onChange={setSnapshotView}
              variant="plain"
              ariaLabel={`${headerTitle} revision`}
              className="http-inspector__revision"
            />
          ) : (
            headerTitle
          )
        }
        metadata={metadataText}
        actions={
          <SegmentedControl
            options={availableTabs}
            value={activeTab}
            onChange={setActiveTab}
            ariaLabel={`${headerTitle} view`}
          />
        }
      />

      {activeTab === "raw" && rawError !== null && canEditRaw ? (
        <div className="http-inspector__notice" role="status">
          {rawError}
        </div>
      ) : null}

      {activeTab === "raw" && editable && bodyTruncated ? (
        <div className="http-inspector__notice" role="status">
          Body too large to edit. Use the Headers tab.
        </div>
      ) : null}

      <div ref={contentRef} className="http-inspector__content">
        {activeTab === "raw" ? (
          <CodeEditor
            value={canEditRaw ? rawDraft : expectedRawText}
            onChange={canEditRaw ? handleRawChange : undefined}
            language="http"
            readOnly={!canEditRaw}
            ariaLabel={`Raw HTTP ${kind}`}
          />
        ) : null}

        {activeTab === "headers" ? (
          <HeadersTable
            headers={activeMessage.headers}
            onChange={canEditHeaders ? onHeadersChange : undefined}
            ariaLabel={`${headerTitle} headers`}
          />
        ) : null}

        {activeTab === "body" ? (
          <>
            <div className="http-inspector__body-bar">
              <span className="http-inspector__body-meta tabular-nums">
                {bodyMetaParts.join(", ")}
              </span>
              {!bodyIsBinary ? (
                <Button
                  aria-pressed={prettyEnabled}
                  onClick={handleTogglePretty}
                >
                  Pretty
                </Button>
              ) : null}
            </div>
            {bodyIsBinary ? (
              <div className="http-inspector__placeholder">
                Binary body ({formatByteSize(activeMessage.sizeBytes)})
              </div>
            ) : bodyText.length === 0 && !canEditBody ? (
              <div className="http-inspector__placeholder">No body</div>
            ) : (
              <CodeEditor
                value={displayedBody}
                onChange={canEditBody ? onBodyChange : undefined}
                language={detectBodyLanguage(resolvedMimeType)}
                readOnly={!canEditBody}
                ariaLabel={`${headerTitle} body`}
              />
            )}
          </>
        ) : null}

        {activeTab === "diff" ? (
          <div
            className="http-diff"
            role="region"
            aria-label={`${headerTitle} line diff`}
          >
            {!hasDiffChanges ? (
              <div className="http-inspector__placeholder">
                No differences between original and modified.
              </div>
            ) : (
              diffLines.map((line, index) => (
                <div
                  key={`${index}-${line.kind}`}
                  className={classNames("http-diff__line", `http-diff__line--${line.kind}`)}
                >
                  <span className="http-diff__number tabular-nums" aria-hidden="true">
                    {line.originalLineNumber ?? ""}
                  </span>
                  <span className="http-diff__number tabular-nums" aria-hidden="true">
                    {line.modifiedLineNumber ?? ""}
                  </span>
                  <span className="http-diff__mark" aria-hidden="true">
                    {line.kind === "added" ? "+" : line.kind === "removed" ? "-" : " "}
                  </span>
                  <span className="http-diff__text">{line.text}</span>
                </div>
              ))
            )}
          </div>
        ) : null}
      </div>
    </div>
  );
}
