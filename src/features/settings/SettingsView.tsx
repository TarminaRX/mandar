import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import {
  FormGroup,
  FormMessage,
  FormRow,
  FormSection,
} from "../../components/layout/FormGroup";
import { Button } from "../../components/primitives/Button";
import { Icon } from "../../components/primitives/Icon";
import { Popover } from "../../components/primitives/Popover";
import {
  SegmentedControl,
  type SegmentedControlOption,
} from "../../components/primitives/SegmentedControl";
import { TextField } from "../../components/primitives/TextField";
import { Toggle } from "../../components/primitives/Toggle";
import { validateProxyConfig } from "../../domain/ruleValidation";
import type {
  CaExportFormat,
  CaInfo,
  ProxyConfig,
  ThemePreference,
} from "../../domain/types";
import { isTauriRuntime } from "../../ipc/client";
import { exportCaCert, regenerateCaCert, updateProxyConfig } from "../../ipc/proxy";
import { ImpersonationSection } from "./ImpersonationSection";
import { KeychainRow } from "./KeychainRow";
import "./SettingsView.css";

export interface SettingsViewProps {
  readonly proxyConfig: ProxyConfig;
  readonly caInfo: CaInfo | null;
  readonly theme: ThemePreference;
  readonly onThemeChange: (theme: ThemePreference) => void;
  readonly liquidGlass: boolean;
  readonly onLiquidGlassChange: (enabled: boolean) => void;
  readonly onProxyConfigUpdated: (config: ProxyConfig) => void;
  readonly onCaInfoUpdated: (info: CaInfo) => void;
  readonly onError: (message: string) => void;
}

const THEME_OPTIONS: readonly SegmentedControlOption<ThemePreference>[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

const BYTES_PER_MEGABYTE = 1024 * 1024;
const CA_ENDPOINT_URL = "http://mandar.local/cert";

function formatMegabytes(bytes: number): string {
  const megabytes = bytes / BYTES_PER_MEGABYTE;
  if (Number.isInteger(megabytes)) {
    return String(megabytes);
  }
  return megabytes.toFixed(2).replace(/\.?0+$/, "");
}

function parseMegabytesToBytes(input: string): number | null {
  const normalized = input.trim().replace(",", ".");
  if (normalized.length === 0) {
    return null;
  }

  const megabytes = Number(normalized);
  if (!Number.isFinite(megabytes) || megabytes <= 0) {
    return null;
  }

  return Math.round(megabytes * BYTES_PER_MEGABYTE);
}

function formatCaDate(timestampMs: number): string {
  if (!Number.isFinite(timestampMs)) {
    return "-";
  }

  return new Intl.DateTimeFormat(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  }).format(new Date(timestampMs));
}

function defaultCaExportPath(format: CaExportFormat): string {
  return `~/Downloads/mandar-ca.${format}`;
}

interface CaExportPopoverProps {
  readonly format: CaExportFormat;
  readonly open: boolean;
  readonly anchorRef: RefObject<HTMLDivElement | null>;
  readonly busy: boolean;
  readonly path: string;
  readonly error: string | null;
  readonly onPathChange: (path: string) => void;
  readonly onClose: () => void;
  readonly onSubmit: () => void;
}

function CaExportPopover({
  format,
  open,
  anchorRef,
  busy,
  path,
  error,
  onPathChange,
  onClose,
  onSubmit,
}: CaExportPopoverProps): ReactElement {
  const title = format === "pem" ? "Export PEM" : "Export DER";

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
          mono
          value={path}
          disabled={busy}
          placeholder={defaultCaExportPath(format)}
          aria-label="CA certificate destination path"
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
            Export
          </Button>
        </div>
      </form>
    </Popover>
  );
}

export function SettingsView({
  proxyConfig,
  caInfo,
  theme,
  onThemeChange,
  liquidGlass,
  onLiquidGlassChange,
  onProxyConfigUpdated,
  onCaInfoUpdated,
  onError,
}: SettingsViewProps): ReactElement {
  const [draft, setDraft] = useState<ProxyConfig>(proxyConfig);
  const [dirty, setDirty] = useState(false);
  const [portInput, setPortInput] = useState(() => String(proxyConfig.listenPort));
  const [maxCaptureMbInput, setMaxCaptureMbInput] = useState(() =>
    formatMegabytes(proxyConfig.maxBodyCaptureBytes),
  );
  const [saving, setSaving] = useState(false);
  const [listenerError, setListenerError] = useState<string | null>(null);
  const [listenerNotice, setListenerNotice] = useState<string | null>(null);

  const [newHost, setNewHost] = useState("");
  const [passthroughBusy, setPassthroughBusy] = useState(false);
  const [passthroughError, setPassthroughError] = useState<string | null>(null);

  const [confirmingRegenerate, setConfirmingRegenerate] = useState(false);
  const [caBusy, setCaBusy] = useState(false);
  const [caError, setCaError] = useState<string | null>(null);
  const [caNotice, setCaNotice] = useState<string | null>(null);
  const [caExportFormat, setCaExportFormat] = useState<CaExportFormat | null>(null);
  const [caExportPath, setCaExportPath] = useState("");
  const [caExportBusy, setCaExportBusy] = useState(false);
  const [caExportError, setCaExportError] = useState<string | null>(null);

  const pemAnchorRef = useRef<HTMLDivElement | null>(null);
  const derAnchorRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (dirty) {
      return;
    }
    setDraft(proxyConfig);
    setPortInput(String(proxyConfig.listenPort));
    setMaxCaptureMbInput(formatMegabytes(proxyConfig.maxBodyCaptureBytes));
  }, [dirty, proxyConfig]);

  function markDirty(): void {
    setDirty(true);
    setListenerNotice(null);
  }

  async function handleApply(): Promise<void> {
    const trimmedPort = portInput.trim();
    const port = Number.parseInt(trimmedPort, 10);
    if (!/^\d+$/.test(trimmedPort)) {
      setListenerError("Port must be an integer between 1 and 65535");
      setListenerNotice(null);
      return;
    }

    const captureBytes = parseMegabytesToBytes(maxCaptureMbInput);
    if (captureBytes === null) {
      setListenerError("Max body capture size must be a positive number of megabytes");
      setListenerNotice(null);
      return;
    }

    const candidate: ProxyConfig = {
      ...draft,
      listenHost: draft.listenHost.trim(),
      listenPort: port,
      // Intercept may have been switched since the first edit here.
      interceptEnabled: proxyConfig.interceptEnabled,
      maxBodyCaptureBytes: captureBytes,
    };

    const validationError = validateProxyConfig(candidate);
    if (validationError !== null) {
      setListenerError(validationError);
      setListenerNotice(null);
      return;
    }

    setListenerError(null);

    if (!isTauriRuntime()) {
      setDraft(candidate);
      setPortInput(String(candidate.listenPort));
      setMaxCaptureMbInput(formatMegabytes(candidate.maxBodyCaptureBytes));
      setDirty(false);
      setListenerNotice("Saved");
      onProxyConfigUpdated(candidate);
      return;
    }

    setSaving(true);
    const result = await updateProxyConfig(candidate);
    setSaving(false);

    if (!result.ok) {
      setListenerError(result.error.message);
      onError(result.error.message);
      return;
    }

    setDraft(result.value);
    setPortInput(String(result.value.listenPort));
    setMaxCaptureMbInput(formatMegabytes(result.value.maxBodyCaptureBytes));
    setDirty(false);
    setListenerNotice("Saved");
    onProxyConfigUpdated(result.value);
  }

  function handleImpersonationSaved(savedConfig: ProxyConfig): void {
    setDraft((previous) => ({ ...previous, impersonation: savedConfig.impersonation }));
    onProxyConfigUpdated(savedConfig);
  }

  async function savePassthroughHosts(nextHosts: readonly string[]): Promise<void> {
    const configForSave: ProxyConfig = {
      ...proxyConfig,
      tlsPassthroughHosts: nextHosts,
    };

    const validationError = validateProxyConfig(configForSave);
    if (validationError !== null) {
      setPassthroughError(validationError);
      return;
    }

    setPassthroughError(null);

    if (!isTauriRuntime()) {
      setDraft((previous) => ({ ...previous, tlsPassthroughHosts: nextHosts }));
      onProxyConfigUpdated(configForSave);
      return;
    }

    setPassthroughBusy(true);
    const result = await updateProxyConfig(configForSave);
    setPassthroughBusy(false);

    if (!result.ok) {
      setPassthroughError(result.error.message);
      onError(result.error.message);
      return;
    }

    setDraft((previous) => ({
      ...previous,
      tlsPassthroughHosts: result.value.tlsPassthroughHosts,
    }));
    onProxyConfigUpdated(result.value);
  }

  function handleAddHost(): void {
    const trimmedHost = newHost.trim();
    if (trimmedHost.length === 0) {
      setPassthroughError("Enter a host or wildcard pattern");
      return;
    }

    const currentHosts = draft.tlsPassthroughHosts;
    if (
      currentHosts.some((host) => host.toLowerCase() === trimmedHost.toLowerCase())
    ) {
      setPassthroughError("Host pattern already exists");
      return;
    }

    setNewHost("");
    void savePassthroughHosts([...currentHosts, trimmedHost]);
  }

  function openCaExportPopover(format: CaExportFormat): void {
    setCaExportPath(defaultCaExportPath(format));
    setCaExportError(null);
    setCaExportFormat(format);
  }

  function closeCaExportPopover(): void {
    setCaExportFormat(null);
    setCaExportError(null);
  }

  async function submitCaExport(format: CaExportFormat): Promise<void> {
    const trimmedPath = caExportPath.trim();
    if (trimmedPath.length === 0) {
      setCaExportError("Enter a file path");
      return;
    }

    setCaExportBusy(true);
    setCaExportError(null);

    const result = await exportCaCert(format, trimmedPath);

    setCaExportBusy(false);

    if (!result.ok) {
      setCaExportError(result.error.message);
      onError(result.error.message);
      return;
    }

    setCaExportFormat(null);
    setCaError(null);
    setCaNotice(`Exported to ${result.value}`);
  }

  async function handleRegenerateCa(): Promise<void> {
    setCaBusy(true);
    setCaError(null);
    setCaNotice(null);

    const result = await regenerateCaCert();

    setCaBusy(false);
    setConfirmingRegenerate(false);

    if (!result.ok) {
      setCaError(result.error.message);
      onError(result.error.message);
      return;
    }

    onCaInfoUpdated(result.value);
    setCaNotice("Root CA regenerated");
  }

  function clearCaMessages(): void {
    setCaError(null);
    setCaNotice(null);
  }

  async function handleCopyEndpoint(): Promise<void> {
    if (typeof navigator === "undefined" || navigator.clipboard === undefined) {
      onError("Clipboard is unavailable");
      return;
    }

    try {
      await navigator.clipboard.writeText(CA_ENDPOINT_URL);
      setCaNotice("Copied endpoint");
    } catch (error) {
      onError(error instanceof Error ? error.message : "Clipboard write failed");
    }
  }

  return (
    <div className="settings-view">
      <div className="settings-view__column">
        <FormSection
          title="Proxy"
          footer={
            <>
              {listenerError !== null ? (
                <FormMessage tone="error">{listenerError}</FormMessage>
              ) : listenerNotice !== null ? (
                <FormMessage tone="neutral">{listenerNotice}</FormMessage>
              ) : null}
              <Button
                variant="prominent"
                disabled={saving || !dirty}
                onClick={() => {
                  void handleApply();
                }}
              >
                {saving ? "Applying" : "Apply"}
              </Button>
            </>
          }
        >
          <FormGroup>
            <FormRow label="Host">
              <TextField
                value={draft.listenHost}
                aria-label="Listen host"
                onChange={(event) => {
                  const listenHost = event.currentTarget.value;
                  setDraft((previous) => ({ ...previous, listenHost }));
                  markDirty();
                }}
              />
            </FormRow>

            <FormRow label="Port">
              <TextField
                value={portInput}
                inputMode="numeric"
                aria-label="Listen port"
                onChange={(event) => {
                  setPortInput(event.currentTarget.value);
                  markDirty();
                }}
              />
            </FormRow>

            <FormRow label="Body capture limit">
              <TextField
                value={maxCaptureMbInput}
                inputMode="decimal"
                aria-label="Body capture limit in megabytes"
                trailingSlot="MB"
                onChange={(event) => {
                  setMaxCaptureMbInput(event.currentTarget.value);
                  markDirty();
                }}
              />
            </FormRow>

            <FormRow
              label="Allow insecure servers"
              description="Accept self-signed and invalid upstream certificates."
            >
              <Toggle
                checked={draft.allowInsecureUpstreamTls}
                onCheckedChange={(allowInsecureUpstreamTls) => {
                  setDraft((previous) => ({
                    ...previous,
                    allowInsecureUpstreamTls,
                  }));
                  markDirty();
                }}
                label="Allow insecure servers"
              />
            </FormRow>
          </FormGroup>
        </FormSection>

        <ImpersonationSection
          proxyConfig={proxyConfig}
          onSaved={handleImpersonationSaved}
          onError={onError}
        />

        <FormSection
          title="Certificate"
          footer={
            <>
              {caError !== null ? (
                <FormMessage tone="error">{caError}</FormMessage>
              ) : caNotice !== null ? (
                <FormMessage tone="neutral">{caNotice}</FormMessage>
              ) : null}
              {confirmingRegenerate ? (
                <>
                  <FormMessage tone="neutral">
                    Devices will need to trust the new certificate.
                  </FormMessage>
                  <Button disabled={caBusy} onClick={() => setConfirmingRegenerate(false)}>
                    Cancel
                  </Button>
                  <Button
                    variant="destructive"
                    disabled={caBusy}
                    onClick={() => {
                      void handleRegenerateCa();
                    }}
                  >
                    {caBusy ? "Regenerating" : "Regenerate"}
                  </Button>
                </>
              ) : (
                <Button
                  disabled={caBusy}
                  onClick={() => {
                    setCaError(null);
                    setCaNotice(null);
                    setConfirmingRegenerate(true);
                  }}
                >
                  Regenerate…
                </Button>
              )}
            </>
          }
        >
          <FormGroup>
            {caInfo === null ? (
              <FormRow label="Name">
                <span className="form-row__value">None</span>
              </FormRow>
            ) : (
              <>
                <FormRow label="Name">
                  <span className="form-row__value">{caInfo.commonName}</span>
                </FormRow>
                <FormRow label="Expires">
                  <span
                    className="form-row__value tabular-nums"
                    title={`Valid from ${formatCaDate(caInfo.validFromMs)}`}
                  >
                    {formatCaDate(caInfo.validToMs)}
                  </span>
                </FormRow>
                <FormRow label="SHA-256">
                  <span className="form-row__value settings-view__fingerprint">
                    {caInfo.fingerprintSha256}
                  </span>
                </FormRow>
                <KeychainRow
                  fingerprint={caInfo.fingerprintSha256}
                  disabled={caBusy}
                  onBusyChange={setCaBusy}
                  onStart={clearCaMessages}
                  onError={setCaError}
                />
              </>
            )}

            <FormRow label="Other devices">
              <span className="form-row__value">{CA_ENDPOINT_URL}</span>
              <Button
                onClick={() => {
                  void handleCopyEndpoint();
                }}
              >
                Copy
              </Button>
            </FormRow>

            <FormRow label="Export">
              <div ref={pemAnchorRef}>
                <Button
                  disabled={caInfo === null || caBusy}
                  onClick={() => openCaExportPopover("pem")}
                >
                  PEM…
                </Button>
              </div>
              <div ref={derAnchorRef}>
                <Button
                  disabled={caInfo === null || caBusy}
                  onClick={() => openCaExportPopover("der")}
                >
                  DER…
                </Button>
              </div>
            </FormRow>
          </FormGroup>
        </FormSection>

        <FormSection title="Bypass">
          <FormGroup>
            {draft.tlsPassthroughHosts.map((host, hostIndex) => (
              <FormRow key={`${host}-${hostIndex}`} label={host}>
                <Button
                  disabled={passthroughBusy}
                  aria-label={`Remove ${host}`}
                  leadingIcon={<Icon name="minus" />}
                  onClick={() => {
                    void savePassthroughHosts(
                      draft.tlsPassthroughHosts.filter(
                        (_, currentIndex) => currentIndex !== hostIndex,
                      ),
                    );
                  }}
                />
              </FormRow>
            ))}

            <FormRow label="Add host" description="Traffic to these hosts stays encrypted.">
              <form
                className="settings-view__add-host"
                onSubmit={(event) => {
                  event.preventDefault();
                  handleAddHost();
                }}
              >
                <TextField
                  value={newHost}
                  disabled={passthroughBusy}
                  placeholder="*.example.com"
                  aria-label="Host to bypass"
                  onChange={(event) => {
                    setNewHost(event.currentTarget.value);
                    setPassthroughError(null);
                  }}
                />
                <Button type="submit" disabled={passthroughBusy || newHost.trim().length === 0}>
                  Add
                </Button>
              </form>
            </FormRow>
          </FormGroup>
          {passthroughError !== null ? (
            <div className="form-section__footer">
              <FormMessage tone="error">{passthroughError}</FormMessage>
            </div>
          ) : null}
        </FormSection>

        <FormSection title="Appearance">
          <FormGroup>
            <FormRow label="Theme">
              <SegmentedControl<ThemePreference>
                options={THEME_OPTIONS}
                value={theme}
                onChange={onThemeChange}
                ariaLabel="Theme"
              />
            </FormRow>
            <FormRow
              label="Liquid Glass"
              description="Experimental. Lets the desktop show through."
            >
              <Toggle
                checked={liquidGlass}
                onCheckedChange={onLiquidGlassChange}
                label="Liquid Glass"
              />
            </FormRow>
          </FormGroup>
        </FormSection>
      </div>

      <CaExportPopover
        format="pem"
        open={caExportFormat === "pem"}
        anchorRef={pemAnchorRef}
        busy={caExportBusy}
        path={caExportPath}
        error={caExportError}
        onPathChange={setCaExportPath}
        onClose={closeCaExportPopover}
        onSubmit={() => {
          void submitCaExport("pem");
        }}
      />

      <CaExportPopover
        format="der"
        open={caExportFormat === "der"}
        anchorRef={derAnchorRef}
        busy={caExportBusy}
        path={caExportPath}
        error={caExportError}
        onPathChange={setCaExportPath}
        onClose={closeCaExportPopover}
        onSubmit={() => {
          void submitCaExport("der");
        }}
      />
    </div>
  );
}
