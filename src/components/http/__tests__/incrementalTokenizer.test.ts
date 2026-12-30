import { Text } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { IncrementalTokenizer, MAX_SEGMENT_LENGTH } from "../incrementalTokenizer";
import type { HighlightLanguage } from "../shikiHighlighter";

const PROPERTY_COLOR = "var(--syntax-property)";
const STRING_COLOR = "var(--syntax-string)";
const NUMBER_COLOR = "var(--syntax-number)";
const TAG_COLOR = "var(--syntax-tag)";
const COMMENT_COLOR = "var(--label-tertiary)";
const PLAIN_COLOR = "var(--label-primary)";
const BOLD_FONT_STYLE = 2;
const NO_TIME_LIMIT = Number.POSITIVE_INFINITY;

function toDocument(source: string): Text {
  return Text.of(source.split("\n"));
}

function readAllTokens(tokenizer: IncrementalTokenizer, document: Text) {
  expect(tokenizer.tokenizeUntil(document.length, NO_TIME_LIMIT)).toBe(true);
  return tokenizer.readTokens([{ from: 0, to: document.length }]);
}

function findToken(source: string, language: HighlightLanguage, text: string, startAt = 0) {
  const document = toDocument(source);
  const position = source.indexOf(text, startAt);
  expect(position).toBeGreaterThanOrEqual(0);
  const tokens = readAllTokens(new IncrementalTokenizer(document, language), document);
  return tokens.find(({ from, to }) => from <= position && position < to)?.token;
}

describe("language colors", () => {
  it("colors JSON keys, strings and values", () => {
    const source = '{\n  "name": "mandar",\n  "count": 42,\n  "ready": true\n}';
    expect(findToken(source, "json", '"name"')?.color).toBe(PROPERTY_COLOR);
    expect(findToken(source, "json", "name")?.color).toBe(PROPERTY_COLOR);
    expect(findToken(source, "json", '"mandar"')?.color).toBe(STRING_COLOR);
    expect(findToken(source, "json", "42")?.color).toBe(NUMBER_COLOR);
    expect(findToken(source, "json", "true")?.color).toBe(NUMBER_COLOR);
  });

  it("colors markup, styles and scripts", () => {
    const html = '<!-- note\nstill --><a href="/x">link</a><script>const total = 7;</script>';
    expect(findToken(html, "html", "still")?.color).toBe(COMMENT_COLOR);
    expect(findToken(html, "html", "href")?.color).toBe(PROPERTY_COLOR);
    expect(findToken(html, "html", "/x")?.color).toBe(STRING_COLOR);
    expect(findToken(html, "html", "a href")?.color).toBe(TAG_COLOR);
    expect(findToken(html, "html", "7")?.color).toBe(NUMBER_COLOR);
    expect(findToken("<item id='1'/>", "xml", "item")?.color).toBe(TAG_COLOR);
    expect(findToken("a { width: 10px }", "css", "width")?.color).toBe(PROPERTY_COLOR);
    expect(findToken("a { color: #333 }", "css", "#333")?.color).toBe(NUMBER_COLOR);
    const constToken = findToken("const total = 7;", "javascript", "const");
    expect((constToken?.fontStyle ?? 0) & BOLD_FONT_STYLE).toBe(BOLD_FONT_STYLE);
  });
});

describe("raw HTTP messages", () => {
  const response =
    'HTTP/1.1 200 OK\nLocation: /a[1]?b={"c"\nContent-Type: application/json\n\n{"Token: x": "y"}';

  it("colors the status and every header name", () => {
    const status = findToken(response, "http", "200");
    expect((status?.fontStyle ?? 0) & BOLD_FONT_STYLE).toBe(BOLD_FONT_STYLE);
    expect(findToken(response, "http", "Location")?.color).toBe(PROPERTY_COLOR);
    expect(findToken(response, "http", "/a[1]")?.color).toBe(PLAIN_COLOR);
    expect(findToken(response, "http", "Content-Type")?.color).toBe(PROPERTY_COLOR);
  });

  it("colors a JSON or HTML body and leaves plain text alone", () => {
    expect(findToken(response, "http", '"Token: x"')?.color).toBe(PROPERTY_COLOR);
    expect(findToken(response, "http", '"y"')?.color).toBe(STRING_COLOR);
    const page = "HTTP/2 200\nA: b\n\n<p>hi</p>";
    expect(findToken(page, "http", "p>hi")?.color).toBe(TAG_COLOR);
    const form = "POST /login HTTP/1.1\nHost: a.test\n\nuser: root\nGET /x";
    expect(findToken(form, "http", "user")?.color).toBe(PLAIN_COLOR);
    expect(findToken(form, "http", "GET")?.fontStyle ?? 0).toBe(0);
    const method = findToken(form, "http", "POST");
    expect((method?.fontStyle ?? 0) & BOLD_FONT_STYLE).toBe(BOLD_FONT_STYLE);
  });
});

describe("IncrementalTokenizer", () => {
  it("covers a long single line across segment boundaries", () => {
    const items = Array.from({ length: 2000 }, (_, index) => ({ id: index, name: "x y" }));
    const source = JSON.stringify(items);
    expect(source.length).toBeGreaterThan(MAX_SEGMENT_LENGTH * 3);
    const document = toDocument(source);
    const tokens = readAllTokens(new IncrementalTokenizer(document, "json"), document);

    let expectedFrom = 0;
    for (const { from, to } of tokens) {
      expect(from).toBe(expectedFrom);
      expectedFrom = to;
    }
    expect(expectedFrom).toBe(source.length);
    expect(findToken(source, "json", '"name"', source.length - 40)?.color).toBe(PROPERTY_COLOR);
  });

  it("matches a fresh pass after edits", () => {
    const original = "<p>one</p>\n<p>two</p>\n\n<p>three</p>";
    const editedSources = [
      original.replace("two", "<!-- two"),
      original.replace("\n", ""),
      `${original}\n<b>`,
      `<!--${original}`,
      "",
    ];

    for (const editedSource of editedSources) {
      const originalDocument = toDocument(original);
      const editedDocument = toDocument(editedSource);
      const editedTokenizer = new IncrementalTokenizer(originalDocument, "html");
      readAllTokens(editedTokenizer, originalDocument);

      let firstChange = 0;
      while (
        firstChange < Math.min(original.length, editedSource.length) &&
        original[firstChange] === editedSource[firstChange]
      ) {
        firstChange += 1;
      }
      editedTokenizer.replaceDocument(editedDocument, firstChange);

      const freshTokenizer = new IncrementalTokenizer(editedDocument, "html");
      const describeTokens = (tokenizer: IncrementalTokenizer) =>
        readAllTokens(tokenizer, editedDocument).map(({ from, to, token }) => [
          from,
          to,
          token.color,
        ]);
      expect(describeTokens(editedTokenizer)).toEqual(describeTokens(freshTokenizer));
    }
  });

  it("stops when the time budget runs out and resumes later", () => {
    const document = toDocument('{"a":\n1}');
    const tokenizer = new IncrementalTokenizer(document, "json");
    expect(tokenizer.tokenizeUntil(document.length, 0)).toBe(false);
    expect(tokenizer.tokenizeUntil(document.length, NO_TIME_LIMIT)).toBe(true);
  });
});
