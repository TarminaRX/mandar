import { describe, expect, it } from "vitest";
import { asFlowId, type HttpHeader, type PendingIntercept } from "../../../domain/types";
import { resolveEditedBodyText } from "../interceptEdits";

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
