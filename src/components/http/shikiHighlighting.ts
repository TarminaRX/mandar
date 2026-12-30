import { RangeSetBuilder, StateEffect, type Extension } from "@codemirror/state";
import {
  Decoration,
  ViewPlugin,
  type DecorationSet,
  type EditorView,
  type ViewUpdate,
} from "@codemirror/view";
import type { ThemedToken } from "shiki/core";
import { IncrementalTokenizer } from "./incrementalTokenizer";
import type { HighlightLanguage } from "./shikiHighlighter";

const TOKENIZE_BUDGET_MS = 12;
const ITALIC_FONT_STYLE = 1;
const BOLD_FONT_STYLE = 2;

const tokenizeMoreEffect = StateEffect.define<null>();
const decorationsByStyle = new Map<string, Decoration>();

function formatTokenStyle(token: ThemedToken): string {
  const fontStyle = token.fontStyle ?? 0;
  let style = `color: ${token.color ?? "inherit"}`;
  if ((fontStyle & ITALIC_FONT_STYLE) !== 0) {
    style += "; font-style: italic";
  }
  if ((fontStyle & BOLD_FONT_STYLE) !== 0) {
    style += "; font-weight: 700";
  }
  return style;
}

function getTokenDecoration(token: ThemedToken): Decoration {
  const style = formatTokenStyle(token);
  const existingDecoration = decorationsByStyle.get(style);
  if (existingDecoration !== undefined) {
    return existingDecoration;
  }

  const decoration = Decoration.mark({ attributes: { style } });
  decorationsByStyle.set(style, decoration);
  return decoration;
}

function findFirstChangedPosition(update: ViewUpdate): number {
  let firstChangedPosition = update.state.doc.length;
  update.changes.iterChangedRanges((_fromOld, _toOld, fromNew) => {
    firstChangedPosition = Math.min(firstChangedPosition, fromNew);
  });
  return firstChangedPosition;
}

class ShikiHighlightPlugin {
  decorations: DecorationSet;
  private readonly tokenizer: IncrementalTokenizer;
  private continuationTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly view: EditorView,
    language: HighlightLanguage,
  ) {
    this.tokenizer = new IncrementalTokenizer(view.state.doc, language);
    this.decorations = this.buildDecorations();
  }

  update(update: ViewUpdate): void {
    if (update.docChanged) {
      this.tokenizer.replaceDocument(update.state.doc, findFirstChangedPosition(update));
    }

    const tokenizeMoreRequested = update.transactions.some((transaction) =>
      transaction.effects.some((effect) => effect.is(tokenizeMoreEffect)),
    );
    if (update.docChanged || update.viewportChanged || tokenizeMoreRequested) {
      this.decorations = this.buildDecorations();
    }
  }

  destroy(): void {
    this.cancelContinuation();
  }

  private buildDecorations(): DecorationSet {
    this.cancelContinuation();
    const reachedViewportEnd = this.tokenizer.tokenizeUntil(
      this.view.viewport.to,
      TOKENIZE_BUDGET_MS,
    );
    if (!reachedViewportEnd) {
      this.continuationTimer = setTimeout(() => {
        this.view.dispatch({ effects: tokenizeMoreEffect.of(null) });
      }, 0);
    }

    const builder = new RangeSetBuilder<Decoration>();
    for (const { from, to, token } of this.tokenizer.readTokens(this.view.visibleRanges)) {
      builder.add(from, to, getTokenDecoration(token));
    }
    return builder.finish();
  }

  private cancelContinuation(): void {
    if (this.continuationTimer !== null) {
      clearTimeout(this.continuationTimer);
      this.continuationTimer = null;
    }
  }
}

export function shikiHighlighting(language: HighlightLanguage): Extension {
  return ViewPlugin.define((view) => new ShikiHighlightPlugin(view, language), {
    decorations: (plugin) => plugin.decorations,
  });
}
