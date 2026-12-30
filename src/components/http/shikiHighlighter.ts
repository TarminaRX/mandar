import cssGrammar from "@shikijs/langs/css";
import htmlGrammar from "@shikijs/langs/html";
import javascriptGrammar from "@shikijs/langs/javascript";
import jsonGrammar from "@shikijs/langs/json";
import xmlGrammar from "@shikijs/langs/xml";
import {
  createHighlighterCoreSync,
  type GrammarState,
  type HighlighterCore,
  type LanguageRegistration,
  type ThemedToken,
  type ThemeRegistration,
} from "shiki/core";
import { createJavaScriptRegexEngine } from "shiki/engine/javascript";

export type HighlightLanguage = "json" | "html" | "xml" | "css" | "javascript" | "http";

export interface TokenizedText {
  readonly tokens: readonly ThemedToken[];
  readonly endState: GrammarState | undefined;
}

const THEME_NAME = "mandar";

// Shiki's own HTTP grammar targets .http files and skips headers such as "Location: /path".
const httpMessageGrammar: LanguageRegistration = {
  name: "http",
  scopeName: "source.http-message",
  embeddedLangs: ["json", "html"],
  repository: {},
  patterns: [
    {
      name: "meta.body.http-message",
      begin: "^\\s*$",
      end: "(?!)",
      patterns: [
        { begin: "^\\s*(?=[\\[{])", end: "(?!)", patterns: [{ include: "source.json" }] },
        { begin: "^\\s*(?=<)", end: "(?!)", patterns: [{ include: "text.html.basic" }] },
        { begin: "^(?=.*\\S)", end: "(?!)" },
      ],
    },
    {
      match: "^(HTTP/[\\d.]+)\\s+(\\d{3})\\b.*$",
      captures: { "1": { name: "punctuation.http-message" }, "2": { name: "keyword.http-message" } },
    },
    {
      match: "^([A-Z][A-Z0-9_-]*)\\s+\\S+(?:\\s+(HTTP/[\\d.]+))?\\s*$",
      captures: { "1": { name: "keyword.http-message" }, "2": { name: "punctuation.http-message" } },
    },
    {
      match: "^([!#$%&'*+\\-.^_`|~0-9A-Za-z]+)(:)",
      captures: {
        "1": { name: "entity.other.attribute-name.http-message" },
        "2": { name: "punctuation.http-message" },
      },
    },
  ],
};

const mandarTheme: ThemeRegistration = {
  name: THEME_NAME,
  type: "light",
  fg: "var(--label-primary)",
  bg: "transparent",
  settings: [
    {
      scope: ["punctuation", "keyword.operator", "meta.brace"],
      settings: { foreground: "var(--label-secondary)" },
    },
    {
      scope: ["keyword", "storage"],
      settings: { foreground: "var(--label-primary)", fontStyle: "bold" },
    },
    {
      scope: ["keyword.operator"],
      settings: { foreground: "var(--label-secondary)", fontStyle: "" },
    },
    {
      scope: [
        "constant.numeric",
        "constant.language",
        "constant.other.color",
        "punctuation.definition.constant",
        "keyword.other.unit",
      ],
      settings: { foreground: "var(--syntax-number)", fontStyle: "" },
    },
    {
      scope: ["string", "punctuation.definition.string", "constant.character", "string.regexp"],
      settings: { foreground: "var(--syntax-string)" },
    },
    {
      scope: [
        "support.type.property-name",
        "punctuation.support.type.property-name",
        "entity.other.attribute-name",
        "meta.object-literal.key",
        "entity.name.function",
        "entity.name.type",
      ],
      settings: { foreground: "var(--syntax-property)" },
    },
    { scope: ["entity.name.tag"], settings: { foreground: "var(--syntax-tag)" } },
    {
      scope: ["comment", "punctuation.definition.comment"],
      settings: { foreground: "var(--label-tertiary)", fontStyle: "italic" },
    },
    { scope: ["invalid"], settings: { foreground: "var(--syntax-invalid)" } },
  ],
};

let sharedHighlighter: HighlighterCore | null = null;

function getSharedHighlighter(): HighlighterCore {
  if (sharedHighlighter === null) {
    sharedHighlighter = createHighlighterCoreSync({
      langs: [
        jsonGrammar,
        htmlGrammar,
        xmlGrammar,
        cssGrammar,
        javascriptGrammar,
        httpMessageGrammar,
      ],
      themes: [mandarTheme],
      engine: createJavaScriptRegexEngine(),
    });
  }
  return sharedHighlighter;
}

export function tokenizeText(
  text: string,
  language: HighlightLanguage,
  startState: GrammarState | undefined,
): TokenizedText {
  const highlighter = getSharedHighlighter();
  // Shiki skips empty lines, but the HTTP grammar needs the blank line that ends the headers.
  const tokenizableText = text.length === 0 ? " " : text;
  const tokenLines = highlighter.codeToTokensBase(tokenizableText, {
    lang: language,
    theme: THEME_NAME,
    ...(startState === undefined ? {} : { grammarState: startState }),
  });
  return {
    tokens: text.length === 0 ? [] : (tokenLines[0] ?? []),
    endState: highlighter.getLastGrammarState(tokenLines),
  };
}
