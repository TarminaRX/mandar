import {
  extractRequestTarget,
  findHeaderValue,
  parseRawHttpMessage,
  restoreLineBreaks,
} from "../../domain/httpFormat";
import type {
  AppResult,
  HttpHeader,
  InterceptDecision,
  PendingIntercept,
} from "../../domain/types";

export interface InterceptDraft {
  readonly method: string;
  readonly url: string;
  readonly status: number | null;
  readonly headers: readonly HttpHeader[];
  readonly bodyText: string;
  /** The raw message exactly as typed, or null while it can be built from the fields above. */
  readonly rawText: string | null;
  /** Why `rawText` cannot be sent. The fields above then hold the last readable version. */
  readonly rawProblem: string | null;
}

export function createInterceptDraft(pending: PendingIntercept): InterceptDraft {
  return {
    method: pending.method,
    url: pending.url,
    status: pending.status,
    headers: pending.headers,
    bodyText: pending.bodyText ?? "",
    rawText: null,
    rawProblem: null,
  };
}

export function editDraftHeaders(
  draft: InterceptDraft,
  headers: readonly HttpHeader[],
): InterceptDraft {
  return { ...draft, headers, rawText: null, rawProblem: null };
}

export function editDraftBody(
  pending: PendingIntercept,
  draft: InterceptDraft,
  editedBody: string,
): InterceptDraft {
  return {
    ...draft,
    bodyText: restoreLineBreaks(editedBody, pending.bodyText ?? "", draft.headers),
    rawText: null,
    rawProblem: null,
  };
}

/** The raw editor only shows the path, so an edited one goes back on the original address. */
function resolveEditedUrl(originalUrl: string, target: string): AppResult<string, string> {
  if (target === extractRequestTarget(originalUrl)) {
    return { ok: true, value: originalUrl };
  }
  if (/^https?:\/\//i.test(target)) {
    return { ok: true, value: target };
  }
  if (!target.startsWith("/")) {
    return { ok: false, error: "The path must start with /" };
  }
  const origin = /^[a-z][a-z0-9+.-]*:\/\/[^/?#]*/i.exec(originalUrl)?.[0] ?? "";
  return { ok: true, value: `${origin}${target}` };
}

function parseEditedMessage(
  pending: PendingIntercept,
  rawText: string,
): AppResult<Omit<InterceptDraft, "rawText" | "rawProblem">, string> {
  const parsed = parseRawHttpMessage(rawText);
  if (!parsed.ok) {
    return parsed;
  }
  const { kind, method, target, status, headers, body } = parsed.value;
  const bodyText = restoreLineBreaks(body, pending.bodyText ?? "", headers);

  if (pending.direction === "response") {
    if (kind !== "response") {
      return { ok: false, error: "The first line must be a status, such as HTTP/1.1 200" };
    }
    return {
      ok: true,
      value: { method: pending.method, url: pending.url, status, headers, bodyText },
    };
  }

  if (method === null || target === null) {
    return { ok: false, error: "The first line must be a request, such as GET / HTTP/1.1" };
  }
  const url = resolveEditedUrl(pending.url, target);
  if (!url.ok) {
    return url;
  }
  // The raw editor shows every method in capitals.
  const isSameMethod = method === pending.method.toUpperCase();
  return {
    ok: true,
    value: {
      method: isSameMethod ? pending.method : method,
      url: url.value,
      status: pending.status,
      headers,
      bodyText,
    },
  };
}

export function editDraftRawText(
  pending: PendingIntercept,
  draft: InterceptDraft,
  rawText: string,
): InterceptDraft {
  const editedMessage = parseEditedMessage(pending, rawText);
  if (!editedMessage.ok) {
    return { ...draft, rawText, rawProblem: editedMessage.error };
  }
  return { ...editedMessage.value, rawText, rawProblem: null };
}

export function resolveEditedBodyText(
  pending: PendingIntercept,
  editedHeaders: readonly HttpHeader[],
  editedBodyText: string,
): string | null {
  if (pending.isBinary || pending.bodyTruncated) {
    return null;
  }

  if (editedBodyText !== (pending.bodyText ?? "")) {
    return editedBodyText;
  }

  // The original bytes only make sense with their original encoding header, so send readable text without it.
  const originalEncoding = findHeaderValue(pending.headers, "content-encoding");
  const editedEncoding = findHeaderValue(editedHeaders, "content-encoding");
  if (originalEncoding !== null && editedEncoding !== originalEncoding) {
    return editedBodyText;
  }

  return null;
}

function areHeadersEqual(first: readonly HttpHeader[], second: readonly HttpHeader[]): boolean {
  if (first.length !== second.length) {
    return false;
  }
  return first.every((header, index) => {
    const otherHeader = second[index];
    return header.name === otherHeader?.name && header.value === otherHeader.value;
  });
}

/** `Forward + Response` sends the same edits as `Forward`, then pauses the answer too. */
export function buildForwardDecision(
  pending: PendingIntercept,
  draft: InterceptDraft,
  pausesResponse: boolean,
): AppResult<InterceptDecision, string> {
  if (draft.rawProblem !== null) {
    return { ok: false, error: draft.rawProblem };
  }

  // "Add Header" starts with an empty row that may never be filled in.
  const headers = draft.headers.filter(
    (header) => header.name.trim() !== "" || header.value.trim() !== "",
  );
  const edits = {
    method: draft.method === pending.method ? null : draft.method,
    url: draft.url === pending.url ? null : draft.url,
    headers,
    bodyText: resolveEditedBodyText(pending, headers, draft.bodyText),
    bodyBase64: null,
  };
  if (pausesResponse) {
    return { ok: true, value: { kind: "forwardAndInterceptResponse", ...edits } };
  }

  const status = draft.status === pending.status ? null : draft.status;
  const isUnedited =
    edits.method === null &&
    edits.url === null &&
    status === null &&
    edits.bodyText === null &&
    areHeadersEqual(headers, pending.headers);
  if (isUnedited) {
    return { ok: true, value: { kind: "forwardOriginal" } };
  }
  return { ok: true, value: { kind: "forwardModified", status, ...edits } };
}
