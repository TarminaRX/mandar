import {
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactElement,
  type RefObject,
} from "react";
import { FormRow } from "../../components/layout/FormGroup";
import { Button } from "../../components/primitives/Button";
import type { ContextMenuItem } from "../../components/primitives/ContextMenu";
import { Icon } from "../../components/primitives/Icon";
import { MenuButton } from "../../components/primitives/MenuButton";
import { Popover } from "../../components/primitives/Popover";
import { SearchField } from "../../components/primitives/SearchField";
import {
  SelectMenu,
  type SelectMenuOption,
} from "../../components/primitives/SelectMenu";
import { TextField } from "../../components/primitives/TextField";
import { Toggle } from "../../components/primitives/Toggle";
import type { FlowFilter, StatusClass } from "../../domain/types";
import { clearHistory, exportSession, importSession } from "../../ipc/flows";
import type { FlowHistoryStore } from "./flowHistoryStore";
import "./HistoryToolbarActions.css";

type MethodFilter = "all" | "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" | "HEAD";

type StatusFilter = "all" | StatusClass;

type SessionPopoverMode = "export" | "import";

const METHOD_OPTIONS: readonly SelectMenuOption<MethodFilter>[] = [
  { value: "all", label: "All" },
  { value: "GET", label: "GET" },
  { value: "POST", label: "POST" },
  { value: "PUT", label: "PUT" },
  { value: "PATCH", label: "PATCH" },
  { value: "DELETE", label: "DELETE" },
  { value: "OPTIONS", label: "OPTIONS" },
  { value: "HEAD", label: "HEAD" },
];

const STATUS_OPTIONS: readonly SelectMenuOption<StatusFilter>[] = [
  { value: "all", label: "All" },
  { value: "2xx", label: "2xx" },
  { value: "3xx", label: "3xx" },
  { value: "4xx", label: "4xx" },
  { value: "5xx", label: "5xx" },
];

const DEFAULT_EXPORT_PATH = "~/Downloads/mandar-session.mandar";

function normalizeMethodFilter(method: string | null): MethodFilter {
  if (method === null) {
    return "all";
  }

  switch (method.toUpperCase()) {
    case "GET":
      return "GET";
    case "POST":
      return "POST";
    case "PUT":
      return "PUT";
    case "PATCH":
      return "PATCH";
    case "DELETE":
      return "DELETE";
    case "OPTIONS":
      return "OPTIONS";
    case "HEAD":
      return "HEAD";
    default:
      return "all";
  }
}

interface SessionPathPopoverProps {
  readonly mode: SessionPopoverMode;
  readonly open: boolean;
  readonly anchorRef: RefObject<HTMLDivElement | null>;
  readonly busy: boolean;
  readonly path: string;
  readonly error: string | null;
  readonly onPathChange: (path: string) => void;
  readonly onClose: () => void;
  readonly onSubmit: () => void;
}

function SessionPathPopover({
  mode,
  open,
  anchorRef,
  busy,
  path,
  error,
  onPathChange,
  onClose,
  onSubmit,
}: SessionPathPopoverProps): ReactElement {
  const isExport = mode === "export";
  const title = isExport ? "Export Session" : "Import Session";
  const confirmLabel = isExport ? "Export" : "Import";

  return (
    <Popover
      open={open}
      onOpenChange={(nextOpen) => {
        if (!nextOpen) {
          onClose();
        }
      }}
      anchorRef={anchorRef}
      align="end"
      width={320}
      ariaLabel={title}
    >
      <form
        className="popover__form"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        <span className="popover__title">{title}</span>
        <TextField
          value={path}
          disabled={busy}
          placeholder={isExport ? DEFAULT_EXPORT_PATH : "/path/to/session.mandar"}
          aria-label="Session file path"
          mono
          onChange={(event) => onPathChange(event.currentTarget.value)}
        />
        {error !== null ? (
          <p className="popover__message popover__message--error" role="alert">
            {error}
          </p>
        ) : null}
        <div className="popover__actions">
          <Button type="button" variant="bordered" onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="prominent"
           
            disabled={busy || path.trim().length === 0}
          >
            {confirmLabel}
          </Button>
        </div>
      </form>
    </Popover>
  );
}

export interface HistoryToolbarActionsProps {
  readonly flowHistory: FlowHistoryStore;
  readonly filter: FlowFilter;
  readonly onFilterChange: (filter: FlowFilter) => void;
  /** A session also carries its rules. */
  readonly onSessionImported: () => Promise<void>;
  readonly onError: (message: string) => void;
  readonly searchFocusSignal: number;
  readonly onSearchFocusHandled: () => void;
}

export function HistoryToolbarActions({
  flowHistory,
  filter,
  onFilterChange,
  onSessionImported,
  onError,
  searchFocusSignal,
  onSearchFocusHandled,
}: HistoryToolbarActionsProps): ReactElement {
  const hasFlows = useSyncExternalStore(
    flowHistory.subscribe,
    () => flowHistory.getHistory().flows.length > 0,
  );
  const [filterOpen, setFilterOpen] = useState(false);
  const [sessionMode, setSessionMode] = useState<SessionPopoverMode | null>(null);
  const [sessionPath, setSessionPath] = useState("");
  const [sessionBusy, setSessionBusy] = useState(false);
  const [sessionError, setSessionError] = useState<string | null>(null);

  const searchWrapperRef = useRef<HTMLDivElement | null>(null);
  const filterAnchorRef = useRef<HTMLDivElement | null>(null);
  const sessionAnchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (searchFocusSignal === 0) {
      return;
    }

    const inputElement = searchWrapperRef.current?.querySelector("input");
    if (inputElement !== null && inputElement !== undefined) {
      inputElement.focus();
      inputElement.select();
    }
    onSearchFocusHandled();
  }, [searchFocusSignal, onSearchFocusHandled]);

  function updateFilter(patch: Partial<FlowFilter>): void {
    onFilterChange({ ...filter, ...patch });
  }

  function handleMethodChange(value: MethodFilter): void {
    updateFilter({ method: value === "all" ? null : value });
  }

  function handleStatusChange(value: StatusFilter): void {
    updateFilter({ statusClass: value === "all" ? null : value });
  }

  function handleSearchChange(value: string): void {
    updateFilter({ search: value.length === 0 ? null : value });
  }

  function openSessionPopover(mode: SessionPopoverMode): void {
    setSessionPath(mode === "export" ? DEFAULT_EXPORT_PATH : "");
    setSessionError(null);
    setSessionMode((current) => (current === mode ? null : mode));
  }

  function closeSessionPopover(): void {
    setSessionMode(null);
    setSessionError(null);
  }

  async function submitSession(mode: SessionPopoverMode): Promise<void> {
    const trimmedPath = sessionPath.trim();
    if (trimmedPath.length === 0) {
      setSessionError("Enter a file path");
      return;
    }

    setSessionBusy(true);
    setSessionError(null);

    const result =
      mode === "export" ? await exportSession(trimmedPath) : await importSession(trimmedPath);

    setSessionBusy(false);

    if (!result.ok) {
      setSessionError(result.error.message);
      onError(result.error.message);
      return;
    }

    setSessionMode(null);
    if (mode === "import") {
      void flowHistory.reload();
      void onSessionImported();
    }
  }

  async function handleClearHistory(): Promise<void> {
    const result = await clearHistory();
    if (!result.ok) {
      onError(result.error.message);
      return;
    }
    flowHistory.clear();
  }

  function handleMoreAction(actionId: string): void {
    switch (actionId) {
      case "import":
        openSessionPopover("import");
        break;
      case "export":
        openSessionPopover("export");
        break;
      case "clear":
        void handleClearHistory();
        break;
      default:
        break;
    }
  }

  const filtersActive =
    filter.method !== null || filter.statusClass !== null || filter.modifiedOnly;

  const moreItems: readonly ContextMenuItem[] = [
    { kind: "item", id: "import", label: "Import Session…" },
    { kind: "item", id: "export", label: "Export Session…" },
    { kind: "separator", id: "separator-clear" },
    {
      kind: "item",
      id: "clear",
      label: "Clear History",
      tone: "destructive",
      disabled: !hasFlows,
    },
  ];

  return (
    <>
      <div className="app-shell__toolbar-group">
        <div ref={filterAnchorRef}>
          <Button
            variant={filtersActive ? "prominent" : "bordered"}
            aria-label="Filter"
            aria-haspopup="dialog"
            aria-expanded={filterOpen}
            title="Filter"
            leadingIcon={<Icon name="filter" />}
            onClick={() => setFilterOpen((current) => !current)}
          />
        </div>

        <div ref={sessionAnchorRef}>
          <MenuButton items={moreItems} onSelect={handleMoreAction} ariaLabel="More" />
        </div>
      </div>

      <div
        ref={searchWrapperRef}
        className="history-toolbar__search"
        data-tauri-drag-region="false"
      >
        <SearchField
          value={filter.search ?? ""}
          onValueChange={handleSearchChange}
          aria-label="Search traffic"
        />
      </div>

      <Popover
        open={filterOpen}
        onOpenChange={setFilterOpen}
        anchorRef={filterAnchorRef}
        align="end"
        width={260}
        ariaLabel="Filter"
        className="history-toolbar__filters"
      >
        <FormRow label="Method">
          <SelectMenu
            options={METHOD_OPTIONS}
            value={normalizeMethodFilter(filter.method)}
            onChange={handleMethodChange}
            variant="plain"
            ariaLabel="Filter by method"
          />
        </FormRow>
        <FormRow label="Status">
          <SelectMenu
            options={STATUS_OPTIONS}
            value={filter.statusClass ?? "all"}
            onChange={handleStatusChange}
            variant="plain"
            ariaLabel="Filter by status"
          />
        </FormRow>
        <FormRow label="Modified only">
          <Toggle
            checked={filter.modifiedOnly}
            onCheckedChange={(modifiedOnly) => updateFilter({ modifiedOnly })}
            label="Modified only"
          />
        </FormRow>
      </Popover>

      {sessionMode !== null ? (
        <SessionPathPopover
          mode={sessionMode}
          open
          anchorRef={sessionAnchorRef}
          busy={sessionBusy}
          path={sessionPath}
          error={sessionError}
          onPathChange={setSessionPath}
          onClose={closeSessionPopover}
          onSubmit={() => {
            void submitSession(sessionMode);
          }}
        />
      ) : null}
    </>
  );
}
