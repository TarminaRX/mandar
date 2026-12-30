import { useEffect, useState, type ReactElement } from "react";
import {
  FormGroup,
  FormMessage,
  FormRow,
  FormSection,
} from "../../components/layout/FormGroup";
import { SelectMenu } from "../../components/primitives/SelectMenu";
import { Toggle } from "../../components/primitives/Toggle";
import type {
  ImpersonationConfig,
  ImpersonationProfileInfo,
  ProxyConfig,
} from "../../domain/types";
import { listImpersonationProfiles, updateProxyConfig } from "../../ipc/proxy";
import {
  browserChoiceFor,
  buildBrowserOptions,
  parseBrowserChoice,
} from "./impersonationChoices";

export interface ImpersonationSectionProps {
  readonly proxyConfig: ProxyConfig;
  readonly onSaved: (config: ProxyConfig) => void;
  readonly onError: (message: string) => void;
}

export function ImpersonationSection({
  proxyConfig,
  onSaved,
  onError,
}: ImpersonationSectionProps): ReactElement {
  const [profiles, setProfiles] = useState<readonly ImpersonationProfileInfo[]>([]);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);

  const { impersonation } = proxyConfig;
  const available = profiles.length > 0;

  useEffect(() => {
    let cancelled = false;
    async function loadProfiles(): Promise<void> {
      const result = await listImpersonationProfiles();
      if (!cancelled && result.ok) {
        setProfiles(result.value);
      }
    }

    void loadProfiles();
    return () => {
      cancelled = true;
    };
  }, []);

  async function saveImpersonation(nextImpersonation: ImpersonationConfig): Promise<void> {
    setSaving(true);
    setSaveError(null);
    const result = await updateProxyConfig({ ...proxyConfig, impersonation: nextImpersonation });
    setSaving(false);

    if (!result.ok) {
      setSaveError(result.error.message);
      onError(result.error.message);
      return;
    }
    onSaved(result.value);
  }

  return (
    <FormSection
      title="Impersonation"
      {...(saveError !== null
        ? { footer: <FormMessage tone="error">{saveError}</FormMessage> }
        : {})}
    >
      <FormGroup>
        <FormRow
          label="Browser impersonation"
          description="Experimental. Servers see a real browser's fingerprint."
        >
          <Toggle
            checked={available && impersonation.enabled}
            disabled={!available || saving}
            onCheckedChange={(enabled) => {
              void saveImpersonation({ ...impersonation, enabled });
            }}
            label="Browser impersonation"
          />
        </FormRow>

        {available && impersonation.enabled ? (
          <FormRow label="Browser">
            <SelectMenu
              variant="plain"
              ariaLabel="Browser to impersonate"
              options={buildBrowserOptions(profiles, saving)}
              value={browserChoiceFor(impersonation.browser)}
              onChange={(choice) => {
                void saveImpersonation({
                  ...impersonation,
                  browser: parseBrowserChoice(choice, profiles),
                });
              }}
            />
          </FormRow>
        ) : null}
      </FormGroup>
    </FormSection>
  );
}
