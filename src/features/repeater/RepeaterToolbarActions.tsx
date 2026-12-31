import { useMemo, useSyncExternalStore, type ReactElement } from "react";
import { Button } from "../../components/primitives/Button";
import { Icon } from "../../components/primitives/Icon";
import { TextField } from "../../components/primitives/TextField";
import {
  findActiveTab,
  findRedirectDraft,
  type RepeaterStore,
  type RepeaterTab,
} from "./repeaterStore";
import "./RepeaterToolbarActions.css";

export interface RepeaterToolbarActionsProps {
  readonly repeater: RepeaterStore;
}

interface RepeaterTabActionsProps {
  readonly repeater: RepeaterStore;
  readonly tab: RepeaterTab;
}

function RepeaterTabActions({ repeater, tab }: RepeaterTabActionsProps): ReactElement {
  const { exchanges, exchangeIndex, draftError } = tab;
  const canFollowRedirect = useMemo(
    () => findRedirectDraft({ exchanges, exchangeIndex, draftError }) !== null,
    [exchanges, exchangeIndex, draftError],
  );
  const isSending = tab.activeSendId !== null;

  return (
    <>
      <TextField
        key={tab.id}
        mono
        autoFocus={tab.draft.targetText === ""}
        className="repeater-toolbar__target"
        aria-label="Target"
        placeholder="https://example.com"
        value={tab.draft.targetText}
        onChange={(event) => repeater.editTarget(event.target.value)}
        onBlur={repeater.commitTarget}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            void repeater.send();
          }
        }}
      />

      {canFollowRedirect ? (
        <Button
          disabled={isSending}
          onClick={() => {
            void repeater.followRedirect();
          }}
        >
          Follow Redirect
        </Button>
      ) : null}

      <div className="app-shell__toolbar-group">
        <Button
          aria-label="Previous request"
          title="Previous Request"
          disabled={isSending || exchangeIndex <= 0}
          leadingIcon={<Icon name="back" />}
          onClick={() => repeater.stepHistory(-1)}
        />
        <Button
          aria-label="Next request"
          title="Next Request"
          disabled={isSending || exchangeIndex >= exchanges.length - 1}
          leadingIcon={<Icon name="forward" />}
          onClick={() => repeater.stepHistory(1)}
        />
      </div>

      {isSending ? (
        <Button className="repeater-toolbar__send" onClick={repeater.cancel}>
          Cancel
        </Button>
      ) : (
        <Button
          variant="prominent"
          className="repeater-toolbar__send"
          title="Send (Cmd+Enter)"
          onClick={() => {
            void repeater.send();
          }}
        >
          Send
        </Button>
      )}
    </>
  );
}

export function RepeaterToolbarActions({
  repeater,
}: RepeaterToolbarActionsProps): ReactElement | null {
  const workspace = useSyncExternalStore(repeater.subscribe, repeater.getWorkspace);
  const activeTab = findActiveTab(workspace);
  if (activeTab === null) {
    return null;
  }
  return <RepeaterTabActions repeater={repeater} tab={activeTab} />;
}
