import type { ReactElement } from "react";

export type IconName =
  | "intercept"
  | "history"
  | "rules"
  | "settings"
  | "search"
  | "close"
  | "plus"
  | "trash"
  | "play"
  | "stop"
  | "forward"
  | "chevronRight"
  | "chevronDown"
  | "check"
  | "copy"
  | "download"
  | "upload"
  | "sidebar"
  | "filter"
  | "edit"
  | "refresh"
  | "shield"
  | "minus"
  | "ellipsis"
  | "chevronsUpDown";

export interface IconProps {
  readonly name: IconName;
  readonly size?: number;
  readonly strokeWidth?: number;
  readonly className?: string;
}

function renderIconShape(name: IconName): ReactElement {
  switch (name) {
    case "intercept":
      return <path d="M3.5 8h16M15.5 4l4 4-4 4M20.5 16h-16M8.5 12l-4 4 4 4" />;
    case "history":
      return (
        <>
          <circle cx="12" cy="12" r="9" />
          <path d="M12 6.75V12l3.5 2.25" />
        </>
      );
    case "rules":
      return (
        <>
          <path d="M3 7.5h3.5M12.5 7.5H21M3 16.5h8.5M17.5 16.5H21" />
          <circle cx="9.5" cy="7.5" r="3" />
          <circle cx="14.5" cy="16.5" r="3" />
        </>
      );
    case "settings":
      return (
        <path
          d="M9.9 4.4L10.2 1.7L13.8 1.7L14.1 4.4L15.9 5.1L18.0 3.5L20.5 6.0L18.9 8.1L19.6 9.9L22.3 10.2L22.3 13.8L19.6 14.1L18.9 15.9L20.5 18.0L18.0 20.5L15.9 18.9L14.1 19.6L13.8 22.3L10.2 22.3L9.9 19.6L8.1 18.9L6.0 20.5L3.5 18.0L5.1 15.9L4.4 14.1L1.7 13.8L1.7 10.2L4.4 9.9L5.1 8.1L3.5 6.0L6.0 3.5L8.1 5.1Z M12 8.4a3.6 3.6 0 1 0 0 7.2a3.6 3.6 0 1 0 0-7.2Z"
          fill="currentColor"
          fillRule="evenodd"
          strokeWidth="1"
        />
      );
    case "search":
      return (
        <>
          <circle cx="11" cy="11" r="6.5" />
          <path d="M16 16l4 4" />
        </>
      );
    case "close":
      return <path d="M6 6l12 12M18 6L6 18" />;
    case "plus":
      return <path d="M12 5v14M5 12h14" />;
    case "trash":
      return (
        <path d="M4 7h16M9.5 7V4.5h5V7M6.5 7l.8 12.5h9.4L17.5 7M10 11v5M14 11v5" />
      );
    case "play":
      return <path d="M8 5.5v13l10.5-6.5L8 5.5Z" />;
    case "stop":
      return <rect x="6.5" y="6.5" width="11" height="11" rx="2" />;
    case "forward":
      return <path d="M4 12h15M13 6l6 6-6 6" />;
    case "chevronRight":
      return <path d="M9 5l7 7-7 7" />;
    case "chevronDown":
      return <path d="M5 9l7 7 7-7" />;
    case "check":
      return <path d="M5 12.5l4.5 4.5L19 7.5" />;
    case "copy":
      return (
        <>
          <rect x="9" y="9" width="11" height="11" rx="2" />
          <path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5" />
        </>
      );
    case "download":
      return <path d="M12 4v11M7.5 10.5L12 15l4.5-4.5M5 19.5h14" />;
    case "upload":
      return <path d="M12 15V4M7.5 8.5L12 4l4.5 4.5M5 19.5h14" />;
    case "sidebar":
      return (
        <>
          <rect x="3.5" y="4.5" width="17" height="15" rx="2.5" />
          <path d="M9 4.5v15" />
        </>
      );
    case "filter":
      return <path d="M4 5h16l-6 7.5V19l-4 1.5v-8L4 5Z" />;
    case "edit":
      return (
        <>
          <path d="M4 20l4.2-1 10.6-10.6a2 2 0 0 0-2.8-2.8L5.4 16.2 4 20Z" />
          <path d="M14.5 7l2.8 2.8" />
        </>
      );
    case "refresh":
      return (
        <>
          <path d="M20 12a8 8 0 1 1-2.34-5.66L20 8.5" />
          <path d="M20 4v4.5h-4.5" />
        </>
      );
    case "shield":
      return (
        <path d="M12 3l7.5 3v5.5c0 4.6-3.1 8.1-7.5 9.5-4.4-1.4-7.5-4.9-7.5-9.5V6L12 3Z" />
      );
    case "minus":
      return <path d="M5 12h14" />;
    case "ellipsis":
      return (
        <g fill="currentColor" stroke="none">
          <circle cx="5" cy="12" r="1.9" />
          <circle cx="12" cy="12" r="1.9" />
          <circle cx="19" cy="12" r="1.9" />
        </g>
      );
    case "chevronsUpDown":
      return <path d="M7 9.5l5-5 5 5M7 14.5l5 5 5-5" />;
  }
}

export function Icon({ name, size = 16, strokeWidth = 1.9, className }: IconProps): ReactElement {
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
      className={className}
    >
      {renderIconShape(name)}
    </svg>
  );
}
