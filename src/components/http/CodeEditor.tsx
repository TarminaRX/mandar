import { useEffect, useRef, type ReactElement } from "react";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { bracketMatching, indentService } from "@codemirror/language";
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
import { classNames } from "../primitives/classNames";
import { shikiHighlighting } from "./shikiHighlighting";
import type { HighlightLanguage } from "./shikiHighlighter";
import "./CodeEditor.css";

export type CodeLanguage = HighlightLanguage | "text";

export interface CodeEditorProps {
  readonly value: string;
  readonly onChange?: ((value: string) => void) | undefined;
  readonly language?: CodeLanguage;
  readonly readOnly?: boolean;
  readonly ariaLabel?: string;
  readonly placeholder?: string;
  readonly className?: string;
}

interface TextChange {
  readonly from: number;
  readonly to: number;
  readonly insert: string;
}

function findTextChange(before: string, after: string): TextChange {
  const sharedLength = Math.min(before.length, after.length);
  let from = 0;
  while (from < sharedLength && before[from] === after[from]) {
    from += 1;
  }

  let suffixLength = 0;
  while (
    suffixLength < sharedLength - from &&
    before[before.length - 1 - suffixLength] === after[after.length - 1 - suffixLength]
  ) {
    suffixLength += 1;
  }

  return {
    from,
    to: before.length - suffixLength,
    insert: after.slice(from, after.length - suffixLength),
  };
}

const indentAfterOpenBracket = indentService.of((context, position) => {
  const line = context.state.doc.lineAt(position);
  const textBeforePosition = line.text.slice(0, position - line.from);
  if (!/[[{]\s*$/.test(textBeforePosition)) {
    return null;
  }
  const lineIndent = context.countColumn(line.text, line.text.search(/\S/));
  return lineIndent + context.unit;
});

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
  ".cm-selectionBackground, .cm-content ::selection": {
    backgroundColor: "var(--accent-blue-tint)",
  },
  // CodeMirror colors a focused selection with this exact selector, so a shorter one loses to it.
  "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground": {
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
  if (language === "text") {
    return [];
  }
  return shikiHighlighting(language);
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
      indentAfterOpenBracket,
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

    externalSyncRef.current = true;
    const nextDocument = value.replace(/\r\n?/g, "\n");
    const isSameTextGrowing = currentDocument !== "" && nextDocument.startsWith(currentDocument);
    if (readOnlyRef.current && !isSameTextGrowing) {
      // New text in a read-only editor is a different message, so the old selection means nothing.
      view.dispatch({
        changes: { from: 0, to: currentDocument.length, insert: value },
        selection: { anchor: 0 },
      });
    } else {
      // Replacing only what differs keeps the cursor beside the text it was in.
      view.dispatch({ changes: findTextChange(currentDocument, nextDocument) });
    }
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
