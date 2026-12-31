import { describe, expect, it } from "vitest";
import { asFlowId, type HttpHeader, type PendingIntercept } from "../../../domain/types";
import {
  buildForwardDecision,
  createInterceptDraft,
  editDraftBody,
  editDraftHeaders,
  editDraftRawText,
  resolveEditedBodyText,
} from "../interceptEdits";

const GZIP_HEADER: HttpHeader = { name: "Content-Encoding", value: "gzip" };
const ADDED_HEADER: HttpHeader = { name: "X-Edited", value: "yes" };

function buildPending(overrides: Partial<PendingIntercept> = {}): PendingIntercept {
  return {
    flowId: asFlowId(1),
    direction: "request",
    startedAtMs: 1_700_000_000_000,
    method: "POST",
    url: "https://api.example.com/items",
    protocol: "HTTP/1.1",
    status: null,
    headers: [],
    bodyText: "original",
    bodyBase64: "b3JpZ2luYWw=",
    isBinary: false,
    bodyTruncated: false,
    ...overrides,
  };
}

describe("resolveEditedBodyText", () => {
  it("leaves the body alone when only other headers change", () => {
    expect(resolveEditedBodyText(buildPending(), [ADDED_HEADER], "original")).toBeNull();

    const compressed = buildPending({ headers: [GZIP_HEADER] });
    expect(
      resolveEditedBodyText(compressed, [GZIP_HEADER, ADDED_HEADER], "original"),
    ).toBeNull();
  });

  it("sends edited text, including a cleared body", () => {
    expect(resolveEditedBodyText(buildPending(), [], "changed")).toBe("changed");
    expect(resolveEditedBodyText(buildPending(), [], "")).toBe("");
  });

  it("sends readable text when the original encoding header is removed or changed", () => {
    const compressed = buildPending({ headers: [GZIP_HEADER] });
    expect(resolveEditedBodyText(compressed, [], "original")).toBe("original");
    expect(
      resolveEditedBodyText(
        compressed,
        [{ name: "Content-Encoding", value: "br" }],
        "original",
      ),
    ).toBe("original");
  });

  it("never sends a truncated or binary body", () => {
    const truncated = buildPending({ headers: [GZIP_HEADER], bodyTruncated: true });
    expect(resolveEditedBodyText(truncated, [], "changed")).toBeNull();

    const binary = buildPending({ bodyText: null, isBinary: true });
    expect(resolveEditedBodyText(binary, [ADDED_HEADER], "")).toBeNull();
  });
});

describe("raw edits", () => {
  const pending = buildPending({
    url: "https://api.example.com:8443/items?page=1",
    headers: [{ name: "Host", value: "api.example.com:8443" }],
  });
  const editRaw = (rawText: string) =>
    editDraftRawText(pending, createInterceptDraft(pending), rawText);

  it("forwards an edited method, path and query to the same server", () => {
    const draft = editRaw("PUT /orders?page=2 HTTP/1.1\nHost: api.example.com:8443\n\noriginal");
    expect(buildForwardDecision(pending, draft, false)).toEqual({
      ok: true,
      value: {
        kind: "forwardModified",
        method: "PUT",
        url: "https://api.example.com:8443/orders?page=2",
        status: null,
        headers: pending.headers,
        bodyText: null,
        bodyBase64: null,
      },
    });
  });

  it("accepts a full address for another server", () => {
    const draft = editRaw("POST http://localhost:3000/items HTTP/1.1\n\noriginal");
    expect(draft.url).toBe("http://localhost:3000/items");
  });

  it("forwards an edited status", () => {
    const response = buildPending({ direction: "response", status: 200 });
    const draft = editDraftRawText(
      response,
      createInterceptDraft(response),
      "HTTP/1.1 503 Unavailable\n\noriginal",
    );
    const decision = buildForwardDecision(response, draft, false);
    expect(decision.ok && decision.value).toMatchObject({ kind: "forwardModified", status: 503 });
  });

  it("refuses to forward text it cannot read instead of dropping the edit", () => {
    for (const rawText of [
      "POST /items HTTP/1.1\nbroken header\n\noriginal",
      "POST items HTTP/1.1\n\noriginal",
      "HTTP/1.1 200 OK\n\noriginal",
    ]) {
      const draft = editRaw(rawText);
      expect(draft.rawText).toBe(rawText);
      expect(buildForwardDecision(pending, draft, false).ok).toBe(false);
      expect(buildForwardDecision(pending, editDraftHeaders(draft, []), false).ok).toBe(true);
    }
  });

  it("does not count a retyped or lowercase original as an edit", () => {
    const lowercase = buildPending({ method: "post" });
    const draft = editDraftRawText(
      lowercase,
      createInterceptDraft(lowercase),
      "POST /items HTTP/1.1\n\noriginal",
    );
    expect(buildForwardDecision(lowercase, draft, false)).toEqual({
      ok: true,
      value: { kind: "forwardOriginal" },
    });
  });
});

describe("line breaks", () => {
  const multipartBody = '--x\r\nContent-Disposition: form-data; name="a"\r\n\r\n1\r\n--x--\r\n';
  const pending = buildPending({
    headers: [{ name: "Content-Type", value: "multipart/form-data; boundary=x" }],
    bodyText: multipartBody,
  });
  const editorText = multipartBody.replaceAll("\r\n", "\n");

  it("keeps an untouched multipart body when only a header changes", () => {
    const draft = editDraftRawText(
      pending,
      createInterceptDraft(pending),
      `POST /items HTTP/1.1\nContent-Type: multipart/form-data; boundary=x\nX-Edited: yes\n\n${editorText}`,
    );
    expect(draft.bodyText).toBe(multipartBody);
    const decision = buildForwardDecision(pending, draft, false);
    expect(decision.ok && decision.value).toMatchObject({ bodyText: null });
  });

  it("puts the line breaks back into an edited multipart body", () => {
    const draft = editDraftBody(
      pending,
      createInterceptDraft(pending),
      editorText.replace("\n1\n", "\n2\n"),
    );
    expect(draft.bodyText).toBe(multipartBody.replace("\r\n1\r\n", "\r\n2\r\n"));
  });
});

describe("header rows", () => {
  it("ignores rows that were added but never filled in", () => {
    const pending = buildPending({ headers: [ADDED_HEADER] });
    const draft = editDraftHeaders(createInterceptDraft(pending), [
      ADDED_HEADER,
      { name: "", value: "" },
    ]);
    expect(buildForwardDecision(pending, draft, false)).toEqual({
      ok: true,
      value: { kind: "forwardOriginal" },
    });
  });
});
