import { useRef, useState, type ReactElement } from "react";
import { CodeEditor } from "../../components/http/CodeEditor";
import { Button } from "../../components/primitives/Button";
import type { ContextMenuItem } from "../../components/primitives/ContextMenu";
import { Icon } from "../../components/primitives/Icon";
import { MenuButton } from "../../components/primitives/MenuButton";
import { Popover } from "../../components/primitives/Popover";
import type { RulesWorkspace } from "./useRulesWorkspace";
import "./RulesToolbarActions.css";

export interface RulesToolbarActionsProps {
  readonly workspace: RulesWorkspace;
}

const MORE_ITEMS: readonly ContextMenuItem[] = [
  { kind: "item", id: "import", label: "Import Rules…" },
  { kind: "item", id: "export", label: "Export Rules…" },
];

export function RulesToolbarActions({ workspace }: RulesToolbarActionsProps): ReactElement {
  const [exportOpen, setExportOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [exportJson, setExportJson] = useState("");
  const [importJson, setImportJson] = useState("");
  const [exportNotice, setExportNotice] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [importBusy, setImportBusy] = useState(false);

  const moreAnchorRef = useRef<HTMLDivElement | null>(null);

  function openExportPopover(): void {
    setExportJson(workspace.exportRulesJson());
    setExportNotice(null);
    setExportOpen(true);
    setImportOpen(false);
  }

  function openImportPopover(): void {
    setImportJson("");
    setImportError(null);
    setImportOpen(true);
    setExportOpen(false);
  }

  async function handleCopyExport(): Promise<void> {
    if (typeof navigator === "undefined" || navigator.clipboard === undefined) {
      setExportNotice("Clipboard is unavailable");
      return;
    }

    try {
      await navigator.clipboard.writeText(exportJson);
      setExportNotice("Copied");
    } catch (error) {
      setExportNotice(error instanceof Error ? error.message : "Copy failed");
    }
  }

  function handleDownloadExport(): void {
    try {
      const blob = new Blob([exportJson], { type: "application/json" });
      const objectUrl = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = objectUrl;
      anchor.download = "brpsuite-rules.json";
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(objectUrl);
      setExportNotice("Downloaded");
    } catch (error) {
      setExportNotice(error instanceof Error ? error.message : "Download failed");
    }
  }

  async function handleSubmitImport(): Promise<void> {
    setImportBusy(true);
    setImportError(null);

    const result = await workspace.importRulesJson(importJson);

    setImportBusy(false);

    if (!result.ok) {
      setImportError(result.error);
      return;
    }

    setImportOpen(false);
    setImportJson("");
  }

  return (
    <>
      <div className="app-shell__toolbar-group">
        <Button
          aria-label="New rule"
          title="New Rule"
          leadingIcon={<Icon name="plus" />}
          onClick={workspace.createNewRule}
        />

        <div ref={moreAnchorRef}>
          <MenuButton
            items={MORE_ITEMS}
            onSelect={(itemId) => {
              if (itemId === "import") {
                openImportPopover();
              } else {
                openExportPopover();
              }
            }}
            ariaLabel="More"
          />
        </div>
      </div>

      <Popover
        open={exportOpen}
        onOpenChange={setExportOpen}
        anchorRef={moreAnchorRef}
        align="end"
        width={460}
        ariaLabel="Export rules JSON"
      >
        <div className="popover__form">
          <span className="popover__title">Export Rules</span>
          <div className="rules-toolbar__popover-editor">
            <CodeEditor
              value={exportJson}
              language="json"
              readOnly
              ariaLabel="Exported rules JSON"
            />
          </div>
          <div className="popover__actions">
            {exportNotice !== null ? (
              <span className="popover__message rules-toolbar__notice">{exportNotice}</span>
            ) : null}
            <div className="rules-toolbar__popover-buttons">
              <Button
                variant="bordered"
                onClick={() => setExportOpen(false)}
              >
                Close
              </Button>
              <Button
                variant="bordered"
                onClick={() => {
                  void handleCopyExport();
                }}
              >
                Copy
              </Button>
              <Button variant="prominent" onClick={handleDownloadExport}>
                Download
              </Button>
            </div>
          </div>
        </div>
      </Popover>

      <Popover
        open={importOpen}
        onOpenChange={setImportOpen}
        anchorRef={moreAnchorRef}
        align="end"
        width={460}
        ariaLabel="Import rules JSON"
      >
        <div className="popover__form">
          <span className="popover__title">Import Rules</span>
          <div className="rules-toolbar__popover-editor">
            <CodeEditor
              value={importJson}
              onChange={setImportJson}
              language="json"
              ariaLabel="Rules JSON to import"
              placeholder='{ "interceptRules": [], "rewriteRules": [] }'
            />
          </div>
          {importError !== null ? (
            <p className="popover__message popover__message--error" role="alert">
              {importError}
            </p>
          ) : null}
          <div className="popover__actions">
            <div className="rules-toolbar__popover-buttons">
              <Button
                variant="bordered"
                disabled={importBusy}
                onClick={() => setImportOpen(false)}
              >
                Cancel
              </Button>
              <Button
                variant="prominent"
                disabled={importBusy || importJson.trim().length === 0}
                onClick={() => {
                  void handleSubmitImport();
                }}
              >
                {importBusy ? "Importing" : "Import"}
              </Button>
            </div>
          </div>
        </div>
      </Popover>
    </>
  );
}
