import { useEffect, useRef, type ReactElement } from "react";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { html } from "@codemirror/lang-html";
import { json } from "@codemirror/lang-json";
import { xml } from "@codemirror/lang-xml";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import {
  HighlightStyle,
  StreamLanguage,
  bracketMatching,
  syntaxHighlighting,
  type StringStream,
} from "@codemirror/language";
import { Compartment, EditorState, type Extension } from "@codemirror/state";
import {
  EditorView,
  drawSelection,
  dropCursor,
  gutters,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  placeholder as codeMirrorPlaceholder,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { classNames } from "../primitives/classNames";
import "./CodeEditor.css";

export type CodeLanguage = "json" | "html" | "xml" | "http" | "text";

export interface CodeEditorProps {
  readonly value: string;
  readonly onChange?: ((value: string) => void) | undefined;
  readonly language?: CodeLanguage;
  readonly readOnly?: boolean;
  readonly ariaLabel?: string;
  readonly placeholder?: string;
  readonly className?: string;
}

interface HttpStreamState {
  kind: "start" | "request-line" | "status-line" | "headers" | "body";
  lineIndex: number;
}

function tokenizeHttpLine(stream: StringStream, state: HttpStreamState): string | null {
  if (stream.sol()) {
    state.lineIndex += 1;

    if (state.kind === "start") {
      if (stream.match(/^HTTP\/[\d.]+/)) {
        state.kind = "status-line";
        return "punctuation";
      }
      if (stream.match(/^[A-Z][A-Z0-9_-]*(?=\s)/)) {
        state.kind = "request-line";
        return "keyword";
      }
      if (stream.match(/^\S+/)) {
        state.kind = "request-line";
        return null;
      }
      stream.skipToEnd();
      return null;
    }

    if (state.kind === "request-line" || state.kind === "status-line") {
      state.kind = "headers";
    }

    if (state.kind === "headers") {
      if (stream.match(/^\s*$/)) {
        state.kind = "body";
        stream.skipToEnd();
        return null;
      }
      if (stream.match(/^[!#$%&'*+\-.^_`|~0-9A-Za-z]+(?=:)/)) {
        return "propertyName";
      }
      if (stream.match(/^:\s*/)) {
        return "punctuation";
      }
      stream.skipToEnd();
      return null;
    }

    if (state.kind === "body") {
      stream.skipToEnd();
      return null;
    }
  }

  if (state.kind === "request-line") {
    if (stream.match(/^\s+/)) {
      return null;
    }
    if (stream.match(/^HTTP\/[\d.]+/)) {
      return "punctuation";
    }
    if (stream.match(/^\S+/)) {
      return null;
    }
  }

  if (state.kind === "status-line") {
    if (stream.match(/^\s+/)) {
      return null;
    }
    if (stream.match(/^\d{3}/)) {
      return "keyword";
    }
    if (stream.match(/^\S+/)) {
      return null;
    }
  }

  stream.next();
  return null;
}

const httpLanguage = StreamLanguage.define<HttpStreamState>({
  name: "http",
  blankLine: (state) => {
    state.kind = "body";
  },
  startState: () => ({ kind: "start", lineIndex: -1 }),
  token: tokenizeHttpLine,
});

const appleHighlightStyle = HighlightStyle.define([
  { tag: tags.keyword, color: "var(--label-primary)", fontWeight: "700" },
  {
    tag: [tags.atom, tags.number, tags.integer, tags.float, tags.bool, tags.null],
    color: "var(--syntax-number)",
  },
  {
    tag: [tags.string, tags.attributeValue, tags.regexp, tags.escape],
    color: "var(--syntax-string)",
  },
  {
    tag: [tags.propertyName, tags.typeName, tags.className, tags.namespace],
    color: "var(--syntax-property)",
  },
  {
    tag: [tags.tagName, tags.labelName],
    color: "var(--syntax-tag)",
  },
  { tag: tags.attributeName, color: "var(--syntax-property)" },
  {
    tag: [tags.comment, tags.docString, tags.meta],
    color: "var(--label-tertiary)",
    fontStyle: "italic",
  },
  {
    tag: [tags.punctuation, tags.operator, tags.bracket],
    color: "var(--label-secondary)",
  },
  { tag: tags.variableName, color: "var(--label-primary)" },
  { tag: tags.invalid, color: "var(--syntax-invalid)" },
]);

const editorTheme = EditorView.theme({
  "&": {
    height: "100%",
    backgroundColor: "transparent",
    color: "var(--label-primary)",
    fontSize: "var(--text-mono)",
    lineHeight: "var(--leading-mono)",
  },
  "&.cm-focused": {
    outline: "none",
  },
  ".cm-scroller": {
    fontFamily: "var(--font-mono)",
    fontSize: "var(--text-mono)",
    letterSpacing: "0",
    lineHeight: "var(--leading-mono)",
    overflow: "auto",
  },
  ".cm-content": {
    padding: "4px 0 12px",
    caretColor: "var(--accent-blue)",
  },
  ".cm-gutters": {
    backgroundColor: "transparent",
    color: "var(--label-tertiary)",
    border: "none",
  },
  ".cm-lineNumbers .cm-gutterElement": {
    minWidth: "calc(var(--inset-text) + 26px)",
    padding: "0 10px 0 var(--inset-text)",
    textAlign: "left",
  },
  ".cm-activeLine": {
    backgroundColor: "transparent",
  },
  "&.cm-focused .cm-activeLine": {
    backgroundColor: "var(--fill-quaternary)",
  },
  ".cm-activeLineGutter": {
    backgroundColor: "transparent",
  },
  ".cm-cursor, .cm-dropCursor": {
    borderLeftColor: "var(--accent-blue)",
  },
  ".cm-selectionBackground, &.cm-focused .cm-selectionBackground, .cm-content ::selection": {
    backgroundColor: "var(--accent-blue-tint)",
  },
  "&.cm-focused .cm-matchingBracket": {
    backgroundColor: "var(--fill-secondary)",
  },
  ".cm-placeholder": {
    color: "var(--label-tertiary)",
  },
  ".cm-panels": {
    backgroundColor: "var(--bg-secondary)",
    color: "var(--label-primary)",
  },
  ".cm-panels.cm-panels-bottom": {
    borderTop: "none",
  },
  ".cm-panel.cm-search": {
    padding: "6px var(--inset-box) 8px",
  },
  ".cm-panel.cm-search [name=close]": {
    top: "10px",
    right: "var(--inset-text)",
  },
  ".cm-panel.cm-search label": {
    fontSize: "var(--text-caption)",
  },
  ".cm-textfield": {
    fontSize: "var(--text-caption)",
    marginLeft: "0",
    padding: "3px 10px",
    backgroundColor: "var(--fill-tertiary)",
    color: "var(--label-primary)",
    border: "none",
    borderRadius: "var(--radius-control)",
  },
  ".cm-button": {
    fontSize: "var(--text-caption)",
    backgroundColor: "var(--fill-tertiary)",
    backgroundImage: "none",
    color: "var(--label-primary)",
    border: "none",
    borderRadius: "var(--radius-control)",
  },
});

function resolveLanguageExtension(language: CodeLanguage): Extension {
  switch (language) {
    case "json":
      return json();
    case "html":
      return html();
    case "xml":
      return xml();
    case "http":
      return httpLanguage;
    case "text":
      return [];
  }
}

export function CodeEditor({
  value,
  onChange,
  language = "text",
  readOnly = false,
  ariaLabel = "Code editor",
  placeholder,
  className,
}: CodeEditorProps): ReactElement {
  const hostRef = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef<EditorView | null>(null);

  const valueRef = useRef(value);
  valueRef.current = value;

  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  const languageRef = useRef(language);
  languageRef.current = language;

  const readOnlyRef = useRef(readOnly);
  readOnlyRef.current = readOnly;

  const ariaLabelRef = useRef(ariaLabel);
  ariaLabelRef.current = ariaLabel;

  const placeholderRef = useRef(placeholder);
  placeholderRef.current = placeholder;

  const languageCompartmentRef = useRef(new Compartment());
  const readOnlyCompartmentRef = useRef(new Compartment());
  const attributesCompartmentRef = useRef(new Compartment());
  const externalSyncRef = useRef(false);

  useEffect(() => {
    const hostElement = hostRef.current;
    if (hostElement === null) {
      return;
    }

    const initialReadOnly = readOnlyRef.current;
    const initialPlaceholder = placeholderRef.current;
    const extensions: Extension[] = [
      // The gutter is transparent, so it scrolls with the code instead of letting long lines slide under it.
      gutters({ fixed: false }),
      lineNumbers(),
      highlightActiveLine(),
      highlightActiveLineGutter(),
      drawSelection(),
      dropCursor(),
      history(),
      bracketMatching(),
      highlightSelectionMatches(),
      keymap.of([...defaultKeymap, ...searchKeymap, ...historyKeymap, indentWithTab]),
      syntaxHighlighting(appleHighlightStyle),
      editorTheme,
      languageCompartmentRef.current.of(resolveLanguageExtension(languageRef.current)),
      readOnlyCompartmentRef.current.of([
        EditorState.readOnly.of(initialReadOnly),
        EditorView.editable.of(!initialReadOnly),
      ]),
      attributesCompartmentRef.current.of(
        EditorView.contentAttributes.of({
          "aria-label": ariaLabelRef.current,
          spellcheck: "false",
          autocapitalize: "off",
          autocomplete: "off",
        }),
      ),
      EditorView.updateListener.of((update) => {
        if (update.docChanged && !externalSyncRef.current) {
          onChangeRef.current?.(update.state.doc.toString());
        }
      }),
    ];

    if (initialPlaceholder !== undefined && initialPlaceholder.length > 0) {
      extensions.push(codeMirrorPlaceholder(initialPlaceholder));
    }

    const view = new EditorView({
      parent: hostElement,
      state: EditorState.create({
        doc: valueRef.current,
        extensions,
      }),
    });

    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  useEffect(() => {
    const view = viewRef.current;
    if (view === null) {
      return;
    }

    const currentDocument = view.state.doc.toString();
    if (currentDocument === value) {
      return;
    }

    const selection = view.state.selection.main;
    const nextAnchor = Math.min(selection.anchor, value.length);
    const nextHead = Math.min(selection.head, value.length);

    externalSyncRef.current = true;
    view.dispatch({
      changes: {
        from: 0,
        to: currentDocument.length,
        insert: value,
      },
      selection: {
        anchor: nextAnchor,
        head: nextHead,
      },
    });
    externalSyncRef.current = false;
  }, [value]);

  useEffect(() => {
    const view = viewRef.current;
    if (view === null) {
      return;
    }

    view.dispatch({
      effects: languageCompartmentRef.current.reconfigure(resolveLanguageExtension(language)),
    });
  }, [language]);

  useEffect(() => {
    const view = viewRef.current;
    if (view === null) {
      return;
    }

    view.dispatch({
      effects: readOnlyCompartmentRef.current.reconfigure([
        EditorState.readOnly.of(readOnly),
        EditorView.editable.of(!readOnly),
      ]),
    });
  }, [readOnly]);

  useEffect(() => {
    const view = viewRef.current;
    if (view === null) {
      return;
    }

    view.dispatch({
      effects: attributesCompartmentRef.current.reconfigure(
        EditorView.contentAttributes.of({
          "aria-label": ariaLabel,
          spellcheck: "false",
          autocapitalize: "off",
          autocomplete: "off",
        }),
      ),
    });
  }, [ariaLabel]);

  return (
    <div
      ref={hostRef}
      className={classNames(
        "code-editor",
        readOnly && "code-editor--read-only",
        className,
      )}
    />
  );
}
