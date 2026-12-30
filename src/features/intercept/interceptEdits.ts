import { findHeaderValue } from "../../domain/httpFormat";
import type { HttpHeader, PendingIntercept } from "../../domain/types";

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
