import { describe, expect, it } from "vitest";
import { asFlowId, type Direction, type PendingIntercept } from "../../../domain/types";
import { applyInterceptEvent, pendingKeyFor, removePending } from "../pendingQueue";

function pause(id: number, direction: Direction): PendingIntercept {
  return {
    flowId: asFlowId(id),
    direction,
    startedAtMs: 0,
    method: "GET",
    url: "https://api.example.com/",
    protocol: "HTTP/1.1",
    status: direction === "response" ? 200 : null,
    headers: [],
    bodyText: "",
    bodyBase64: "",
    isBinary: false,
    bodyTruncated: false,
  };
}

describe("pending queue", () => {
  it("keeps a response that pauses before its request is confirmed as forwarded", () => {
    const request = pause(1, "request");
    const response = pause(1, "response");
    const queue = applyInterceptEvent([request], { kind: "queued", intercept: response });

    expect(removePending(queue, pendingKeyFor(request))).toEqual([response]);
    expect(
      applyInterceptEvent(queue, {
        kind: "resolved",
        flowId: request.flowId,
        direction: "request",
      }),
    ).toEqual([response]);
  });

  it("replaces everything it knew with a snapshot", () => {
    const current = [pause(3, "request")];
    expect(applyInterceptEvent([pause(1, "request")], { kind: "snapshot", pending: current })).toEqual(
      current,
    );
  });
});
