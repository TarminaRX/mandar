import type { ReactElement, ReactNode } from "react";
import { classNames } from "../primitives/classNames";
import "./PaneHeader.css";

export interface PaneHeaderProps {
  readonly title: ReactNode;
  readonly metadata?: ReactNode;
  readonly actions?: ReactNode;
  readonly className?: string;
}

export function PaneHeader({ title, metadata, actions, className }: PaneHeaderProps): ReactElement {
  return (
    <div className={classNames("pane-header", className)}>
      <div className="pane-header__leading">
        <span className="pane-header__title">{title}</span>
        {metadata !== undefined && metadata !== null ? (
          <span className="pane-header__metadata tabular-nums">{metadata}</span>
        ) : null}
      </div>
      {actions !== undefined && actions !== null ? (
        <div className="pane-header__actions">{actions}</div>
      ) : null}
    </div>
  );
}
