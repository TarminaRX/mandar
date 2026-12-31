import { describe, expect, it } from "vitest";
import type { FlowDetail, RepeaterRequest } from "../../../domain/types";
import {
  buildDraftFromFlow,
  buildRedirectDraft,
  commitTarget,
  createBlankDraft,
  describeDraft,
  findUnseenBodySize,
  prepareRequest,
  type PreparedRequest,
  type RepeaterDraft,
} from "../repeaterDraft";
import { makeFlowDetail, makeSnapshot } from "./flowDetailFixture";

function draftFromFlow(detail: FlowDetail): RepeaterDraft {
  const result = buildDraftFromFlow(detail);
  if (!result.ok) {
    throw new Error(result.error);
  }
  return result.value;
}

function prepare(draft: RepeaterDraft): PreparedRequest {
  const result = prepareRequest(draft);
  if (!result.ok) {
    throw new Error(result.error);
  }
  return result.value;
}

function prepareError(draft: RepeaterDraft): string | null {
  const result = prepareRequest(draft);
  return result.ok ? null : result.error;
}

function blankDraftFor(targetText: string): RepeaterDraft {
  return { ...createBlankDraft(), targetText };
}

function headerValue(request: RepeaterRequest, name: string): string | undefined {
  return request.headers.find((header) => header.name === name)?.value;
}

describe("target", () => {
  it("moves a pasted address into the request without normalizing its path", () => {
    const draft = commitTarget(blankDraftFor("https://Example.com:8443/a/../b?q=1#top"));

    expect(draft.targetText).toBe("https://example.com:8443");
    expect(draft.rawText).toContain("GET /a/../b?q=1 HTTP/1.1\nHost: example.com:8443\n");
  });

  it("keeps replacement patterns in a pasted path literal", () => {
    expect(commitTarget(blankDraftFor("example.com/$1/$&")).rawText).toContain("GET /$1/$& HTTP");
  });

  it("assumes https, except for this machine", () => {
    expect(commitTarget(blankDraftFor("example.com")).targetText).toBe("https://example.com");
    expect(commitTarget(blankDraftFor("localhost:3000")).targetText).toBe("http://localhost:3000");
    expect(commitTarget(blankDraftFor("127.0.0.1:80")).targetText).toBe("http://127.0.0.1");
  });

  it("updates the Host header only while it follows the target", () => {
    const followed = commitTarget(blankDraftFor("a.example"));
    const moved = commitTarget({ ...followed, targetText: "b.example" });
    expect(moved.rawText).toContain("\nHost: b.example\n");

    const custom = {
      ...moved,
      rawText: moved.rawText.replace("Host: b.example", "Host: internal"),
      targetText: "c.example",
    };
    expect(commitTarget(custom).rawText).toContain("\nHost: internal\n");
  });

  it("rejects what cannot be sent", () => {
    for (const targetText of ["", "ws://example.com", "ftp://example.com", "user@example.com"]) {
      expect(prepareError(blankDraftFor(targetText))).toContain("Enter an address");
    }
  });
});

describe("prepareRequest", () => {
  it("reports a broken request line or header", () => {
    const draft = commitTarget(blankDraftFor("example.com"));
    expect(prepareError({ ...draft, rawText: "" })).not.toBeNull();
    expect(prepareError({ ...draft, rawText: "HTTP/1.1 200 OK\n\n" })).toContain("first line");
    expect(prepareError({ ...draft, rawText: "GET users HTTP/1.1\n\n" })).toContain("start with /");
    expect(prepareError({ ...draft, rawText: "GET / HTTP/1.1\nbroken\n\n" })).toContain("broken");
  });

  it("corrects the visible Content-Length to the size in bytes", () => {
    const draft = commitTarget(blankDraftFor("example.com"));
    const rawText = "POST / HTTP/1.1\nHost: example.com\ncontent-length: 1\n\ncontent-length: é";
    const prepared = prepare({ ...draft, rawText });

    expect(prepared.draft.rawText).toBe(
      "POST / HTTP/1.1\nHost: example.com\ncontent-length: 18\n\ncontent-length: é",
    );
  });
});

describe("requests from History", () => {
  it("rebuilds the request with its address", () => {
    const { request } = prepare(draftFromFlow(makeFlowDetail({}, { port: 8443 })));

    expect(request.method).toBe("GET");
    expect(request.url).toBe("https://api.example.com:8443/users?page=2");
  });

  it("starts from what the server received", () => {
    const detail: FlowDetail = {
      ...makeFlowDetail({ headers: [{ name: "X-Version", value: "original" }] }),
      requestModified: makeSnapshot({ headers: [{ name: "X-Version", value: "modified" }] }),
    };
    expect(headerValue(prepare(draftFromFlow(detail)).request, "X-Version")).toBe("modified");
  });

  it("adds the Host header that HTTP/2 leaves out", () => {
    const { request } = prepare(draftFromFlow(makeFlowDetail({ headers: [] })));
    expect(request.headers).toEqual([{ name: "Host", value: "api.example.com" }]);
  });

  it("drops the encoding header of a body it already decompressed", () => {
    const detail = makeFlowDetail({
      headers: [{ name: "Content-Encoding", value: "gzip" }],
      bodyText: "plain",
    });
    const { request } = prepare(draftFromFlow(detail));
    expect(headerValue(request, "Content-Encoding")).toBeUndefined();
    expect(request.body).toEqual({ kind: "text", text: "plain" });
  });

  it("sends an unedited body byte for byte", () => {
    const bodyText = "--x\r\n\r\nline one\nline two\r\n--x--\r\n";
    const draft = draftFromFlow(makeFlowDetail({ bodyText }, { method: "POST" }));

    expect(draft.rawText).not.toContain("\r");
    expect(prepare(draft).request.body).toEqual({ kind: "text", text: bodyText });
  });

  it("restores the line breaks of an edited multipart body", () => {
    const draft = draftFromFlow(makeFlowDetail({ bodyText: "--x\r\nold\r\n" }, { method: "POST" }));
    const edited = { ...draft, rawText: draft.rawText.replace("old", "new") };
    expect(prepare(edited).request.body).toEqual({ kind: "text", text: "--x\r\nnew\r\n" });
  });

  it("sends a binary body unchanged until text replaces it", () => {
    const detail = makeFlowDetail(
      {
        headers: [{ name: "Content-Length", value: "3" }],
        isBinary: true,
        bodyText: null,
        bodyBase64: "AAH/",
        sizeBytes: 3,
      },
      { method: "POST" },
    );
    const draft = draftFromFlow(detail);
    expect(findUnseenBodySize(draft)).toBe(3);
    expect(prepare(draft).request.body).toEqual({ kind: "binary", base64: "AAH/" });
    expect(prepare(draft).draft.rawText).toContain("Content-Length: 3");

    const replaced = { ...draft, rawText: `${draft.rawText}text` };
    expect(findUnseenBodySize(replaced)).toBeNull();
    expect(prepare(replaced).request.body).toEqual({ kind: "text", text: "text" });
  });
});

describe("redirects", () => {
  const loginDraft = commitTarget({
    ...blankDraftFor("https://example.com"),
    rawText:
      "POST /login HTTP/1.1\nHost: \nCookie: a=1\nContent-Type: text/plain\nContent-Length: 2\n\nhi",
  });

  it("turns a redirected POST into a GET without its body", () => {
    const redirect = buildRedirectDraft(loginDraft, 302, [{ name: "Location", value: "home?x=1" }]);
    expect(redirect?.rawText).toBe("GET /home?x=1 HTTP/1.1\nHost: example.com\nCookie: a=1\n\n");
  });

  it("repeats the request for 307 but keeps cookies on their own site", () => {
    const redirect = buildRedirectDraft(loginDraft, 307, [
      { name: "location", value: "https://other.example/next" },
    ]);
    expect(redirect?.targetText).toBe("https://other.example");
    expect(redirect?.rawText).toBe(
      "POST /next HTTP/1.1\nHost: other.example\nContent-Type: text/plain\nContent-Length: 2\n\nhi",
    );
  });

  it("ignores responses that lead nowhere", () => {
    expect(buildRedirectDraft(loginDraft, 200, [{ name: "Location", value: "/" }])).toBeNull();
    expect(buildRedirectDraft(loginDraft, 302, [])).toBeNull();
    expect(
      buildRedirectDraft(loginDraft, 302, [{ name: "Location", value: "myapp://open" }]),
    ).toBeNull();
  });
});

describe("describeDraft", () => {
  it("names a tab after its request", () => {
    expect(describeDraft(createBlankDraft())).toBe("New Request");
    expect(describeDraft(draftFromFlow(makeFlowDetail()))).toBe("GET /users?page=2");
  });
});
