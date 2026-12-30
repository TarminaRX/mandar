import type { Text } from "@codemirror/state";
import type { GrammarState, ThemedToken } from "shiki/core";
import { tokenizeText, type HighlightLanguage } from "./shikiHighlighter";

// Minified bodies can be one huge line, so long lines are split into segments that carry grammar state across.
export const MAX_SEGMENT_LENGTH = 5000;

interface TokenizedSegment {
  readonly from: number;
  readonly to: number;
  readonly startState: GrammarState | undefined;
  readonly endState: GrammarState | undefined;
}

export interface VisibleRange {
  readonly from: number;
  readonly to: number;
}

export interface PositionedToken {
  readonly from: number;
  readonly to: number;
  readonly token: ThemedToken;
}

export class IncrementalTokenizer {
  private segments: TokenizedSegment[] = [];
  private visibleTokensBySegmentStart = new Map<number, readonly ThemedToken[]>();

  constructor(
    private document: Text,
    private readonly language: HighlightLanguage,
  ) {}

  replaceDocument(document: Text, firstChangedPosition: number): void {
    this.document = document;
    this.segments.length = this.findSegmentIndex(firstChangedPosition);
    this.visibleTokensBySegmentStart.clear();
  }

  tokenizeUntil(position: number, timeBudgetMs: number): boolean {
    const deadline = performance.now() + timeBudgetMs;
    while (!this.isTokenizedUntil(position)) {
      if (performance.now() >= deadline) {
        return false;
      }
      this.tokenizeNextSegment();
    }
    return true;
  }

  readTokens(visibleRanges: readonly VisibleRange[]): PositionedToken[] {
    const positionedTokens: PositionedToken[] = [];
    const tokensStillVisible = new Map<number, readonly ThemedToken[]>();
    let nextUnreadIndex = 0;

    for (const visibleRange of visibleRanges) {
      let index = Math.max(nextUnreadIndex, this.findSegmentIndex(visibleRange.from));
      for (; index < this.segments.length; index += 1) {
        const segment = this.segments[index];
        if (segment === undefined || segment.from > visibleRange.to) {
          break;
        }

        const segmentTokens = this.readSegmentTokens(segment);
        tokensStillVisible.set(segment.from, segmentTokens);
        for (const token of segmentTokens) {
          const from = segment.from + token.offset;
          const to = from + token.content.length;
          if (to > from) {
            positionedTokens.push({ from, to, token });
          }
        }
      }
      nextUnreadIndex = index;
    }

    this.visibleTokensBySegmentStart = tokensStillVisible;
    return positionedTokens;
  }

  private isTokenizedUntil(position: number): boolean {
    const lastSegment = this.segments[this.segments.length - 1];
    if (lastSegment === undefined) {
      return false;
    }
    return lastSegment.to >= Math.min(position, this.document.length);
  }

  private tokenizeNextSegment(): void {
    const previousSegment = this.segments[this.segments.length - 1];
    const from = previousSegment === undefined ? 0 : this.findNextSegmentStart(previousSegment);
    const lineEnd = this.document.lineAt(from).to;
    const to = Math.min(from + MAX_SEGMENT_LENGTH, lineEnd);
    const startState = previousSegment?.endState;
    const { endState } = tokenizeText(
      this.document.sliceString(from, to),
      this.language,
      startState,
    );
    this.segments.push({ from, to, startState, endState });
  }

  private findNextSegmentStart(segment: TokenizedSegment): number {
    const endsAtLineBreak = segment.to === this.document.lineAt(segment.to).to;
    return endsAtLineBreak ? segment.to + 1 : segment.to;
  }

  private findSegmentIndex(position: number): number {
    let low = 0;
    let high = this.segments.length;
    while (low < high) {
      const middle = Math.floor((low + high) / 2);
      const segment = this.segments[middle];
      if (segment !== undefined && segment.to < position) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    return low;
  }

  private readSegmentTokens(segment: TokenizedSegment): readonly ThemedToken[] {
    const cachedTokens = this.visibleTokensBySegmentStart.get(segment.from);
    if (cachedTokens !== undefined) {
      return cachedTokens;
    }
    const segmentText = this.document.sliceString(segment.from, segment.to);
    return tokenizeText(segmentText, this.language, segment.startState).tokens;
  }
}
