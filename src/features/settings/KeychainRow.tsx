import { useEffect, useState, type ReactElement } from "react";
import { FormRow } from "../../components/layout/FormGroup";
import { Button } from "../../components/primitives/Button";
import type { AppResult, CaTrust } from "../../domain/types";
import { isTauriRuntime } from "../../ipc/client";
import { getCaTrust, installCaInKeychain, removeCaFromKeychain } from "../../ipc/keychain";

export interface KeychainRowProps {
  readonly fingerprint: string;
  readonly disabled: boolean;
  readonly onBusyChange: (busy: boolean) => void;
  readonly onStart: () => void;
  readonly onError: (message: string) => void;
}

type KeychainTask = "installing" | "removing";

interface KnownTrust {
  readonly fingerprint: string;
  readonly trust: CaTrust;
}

export function KeychainRow({
  fingerprint,
  disabled,
  onBusyChange,
  onStart,
  onError,
}: KeychainRowProps): ReactElement {
  const [knownTrust, setKnownTrust] = useState<KnownTrust | null>(null);
  const [task, setTask] = useState<KeychainTask | null>(null);

  // A regenerated certificate must not inherit the old one's status while the new check runs.
  const trust =
    knownTrust !== null && knownTrust.fingerprint === fingerprint ? knownTrust.trust : null;

  useEffect(() => {
    if (!isTauriRuntime() || task !== null) {
      return;
    }

    let cancelled = false;
    async function refreshTrust(): Promise<void> {
      const result = await getCaTrust();
      if (cancelled) {
        return;
      }
      if (result.ok) {
        setKnownTrust({ fingerprint, trust: result.value });
      } else {
        onError(result.error.message);
      }
    }

    function handleFocus(): void {
      void refreshTrust();
    }

    void refreshTrust();
    window.addEventListener("focus", handleFocus);
    return () => {
      cancelled = true;
      window.removeEventListener("focus", handleFocus);
    };
  }, [fingerprint, task, onError]);

  async function runTask(
    nextTask: KeychainTask,
    request: () => Promise<AppResult<CaTrust>>,
  ): Promise<void> {
    setTask(nextTask);
    onBusyChange(true);
    onStart();

    const result = await request();

    setTask(null);
    onBusyChange(false);

    if (result.ok) {
      setKnownTrust({ fingerprint, trust: result.value });
      return;
    }
    if (result.error.code !== "keychain_cancelled") {
      onError(result.error.message);
    }
  }

  if (trust === "trusted") {
    return (
      <FormRow label="Keychain">
        <span className="form-row__value">Trusted</span>
        <Button
          disabled={disabled || task !== null}
          onClick={() => {
            void runTask("removing", removeCaFromKeychain);
          }}
        >
          {task === "removing" ? "Removing" : "Remove"}
        </Button>
      </FormRow>
    );
  }

  return (
    <FormRow label="Keychain" description="Lets this Mac open HTTPS sites through the proxy.">
      <Button
        disabled={disabled || task !== null || trust === null}
        onClick={() => {
          void runTask("installing", installCaInKeychain);
        }}
      >
        {task === "installing" ? "Installing" : "Install"}
      </Button>
    </FormRow>
  );
}
