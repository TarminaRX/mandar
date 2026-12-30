import type { ReactElement, ReactNode } from "react";
import { classNames } from "../primitives/classNames";
import "./FormGroup.css";

export interface FormSectionProps {
  readonly title?: string;
  readonly footer?: ReactNode;
  readonly children: ReactNode;
}

export function FormSection({ title, footer, children }: FormSectionProps): ReactElement {
  return (
    <section className="form-section">
      {title !== undefined ? <h2 className="form-section__title">{title}</h2> : null}
      {children}
      {footer !== undefined ? <div className="form-section__footer">{footer}</div> : null}
    </section>
  );
}

export function FormGroup({ children }: { readonly children: ReactNode }): ReactElement {
  return <div className="form-group">{children}</div>;
}

export interface FormRowProps {
  readonly label: string;
  readonly description?: string;
  readonly className?: string;
  readonly children?: ReactNode;
}

export function FormRow({ label, description, className, children }: FormRowProps): ReactElement {
  return (
    <div className={classNames("form-row", className)}>
      <div className="form-row__text">
        <span>{label}</span>
        {description !== undefined ? (
          <span className="form-row__description">{description}</span>
        ) : null}
      </div>
      <div className="form-row__control">{children}</div>
    </div>
  );
}

export interface FormMessageProps {
  readonly tone: "neutral" | "error";
  readonly children: ReactNode;
}

export function FormMessage({ tone, children }: FormMessageProps): ReactElement {
  return (
    <p
      className={classNames("form-message", tone === "error" && "form-message--error")}
      role={tone === "error" ? "alert" : "status"}
    >
      {children}
    </p>
  );
}
