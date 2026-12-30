import type { ReactElement, ReactNode } from "react";
import { classNames } from "./classNames";
import "./EmptyState.css";

export interface EmptyStateProps {
  readonly icon?: ReactNode;
  readonly title: string;
  readonly subtitle?: string;
  readonly action?: ReactNode;
  readonly className?: string;
}

export function EmptyState({
  icon,
  title,
  subtitle,
  action,
  className,
}: EmptyStateProps): ReactElement {
  return (
    <div className={classNames("empty-state", className)}>
      {icon !== undefined && icon !== null ? (
        <span className="empty-state__icon" aria-hidden="true">
          {icon}
        </span>
      ) : null}
      <p className="empty-state__title">{title}</p>
      {subtitle !== undefined ? <p className="empty-state__subtitle">{subtitle}</p> : null}
      {action !== undefined && action !== null ? (
        <div className="empty-state__action">{action}</div>
      ) : null}
    </div>
  );
}
