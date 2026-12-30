# brpsuite Design System & Component Guide

This document defines the visual language, exact design tokens, and frontend component architecture for `brpsuite`. The aesthetic translates Apple's system design language (extracted directly from `design-appl/iOS and iPadOS 27 (Community) (Copy).fig`) into a calm, high-craft desktop HTTP/HTTPS proxy inspired by Apple's pro macOS tools, while strictly honoring `AGENTS.md` and `PRINCIPLES.md`.

## 1. Design Philosophy

If Apple designed a lightweight MITM proxy, it would feel quiet, immediate, and instrument-grade:

- **Content first, chrome second**: Full-bleed split panes and edge-to-edge data tables dominate the window. Chrome recedes into translucent materials and muted neutral fills.
- **Tactile precision over visual noise**: Depth comes from subtle tonal separation between sidebar, canvas, and inspector, plus crisp translucent floating controls. Never stack rounded cards on top of cards.
- **Medium-DPI desktop rhythm**: Calibrated to an X/Twitter and macOS pro-app density baseline. Enough breathing room to scan 30+ requests without fatigue, never oversized mobile padding.
- **Zero visual clutter**: Short, direct labels (`Intercept`, `History`, `Rules`, `Settings`, `Forward`, `Drop`). No decorative badges, no colored status dots, no filler copy.
- **Light and Dark as first-class equals**: Every surface, label, fill, material, and semantic HTTP color resolves through CSS custom properties extracted from Apple's Light and Dark color contrast tables.

## 2. Provenance & Reference Sources

All tokens in this specification come directly from two local project sources:

1. **Apple System Reference**: `design-appl/iOS and iPadOS 27 (Community) (Copy).fig`
   - Decoded variable collections: `Color Scheme` (85 vars), `Color Contrast` (124 vars), `Dimensions` (45 vars), `Dynamic Type` (22 vars), `Text Leading` (151 vars), and `Materials` / `Effect Styles`.
   - Inspected component pages: `Materials`, `Sidebars`, `Toolbars`, `Buttons`, `Segmented Controls`, `Lists`, `Text Fields`, `Menus`, `Popovers`, `Toggles`, `Windows`, and `Empty States`.
2. **Local Font Library (`design-references` skill)**: `/Users/renz/Documents/Personal Projects/design-references/FONTS/`
   - Primary UI family: `Image Future` (`FONTS/Image Future/Fonts-WOFF2/`), weights `400`, `400 italic`, `500`, `600`, `700`.
   - Optional display/heading accent: `Owners` (`FONTS/owners/`).
   - Code and HTTP wire monospace: System monospace stack (`ui-monospace, "SF Mono", Menlo, Consolas, monospace`).

## 3. Color & Material Tokens

Values below are extracted directly from the `.fig` `Color Contrast` and `Materials` tables, with minor desktop window grounding for full-bleed dark surfaces.

### Surface, Text, Fill & Separator Matrix

| Token | Light | Dark | Usage |
| --- | --- | --- | --- |
| --bg-primary | #FFFFFF | #111113 | Primary editor, history table, and inspector canvas |
| --bg-secondary | #F2F2F7 | #1C1C1E | Recessed panes, filter strips, grouped backing |
| --bg-tertiary | #FFFFFF | #2C2C2E | Nested recessed wells inside dark panes |
| --bg-elevated | #FFFFFF | #1C1C1E | Popovers, menus, modal sheets |
| --bg-sidebar-active | #EDF4FA | #141517 | Active window translucent sidebar tint |
| --bg-sidebar-inactive | #F4F7FA | #131414 | Unfocused window sidebar tint |
| --bg-sidebar-selected | rgba(0, 136, 255, 0.12) | rgba(255, 255, 255, 0.10) | Active navigation row highlight |
| --label-primary | #000000 | #FFFFFF | Primary headings, active text, request paths |
| --label-secondary | rgba(60, 60, 67, 0.60) | rgba(235, 235, 245, 0.70) | Hosts, column labels, secondary metadata |
| --label-tertiary | rgba(60, 60, 67, 0.36) | rgba(235, 235, 245, 0.38) | Placeholders, timestamps, disabled text |
| --label-quaternary | rgba(60, 60, 67, 0.18) | rgba(235, 235, 245, 0.16) | Subtle empty-state glyphs, inactive marks |
| --fill-primary | rgba(120, 120, 120, 0.20) | rgba(120, 120, 128, 0.36) | Pressed/strong neutral control fill |
| --fill-secondary | rgba(120, 120, 128, 0.16) | rgba(120, 120, 128, 0.32) | Hover neutral control fill |
| --fill-tertiary | rgba(118, 118, 128, 0.12) | rgba(118, 118, 128, 0.24) | Segmented track, bordered buttons, input wells |
| --fill-quaternary | rgba(116, 116, 128, 0.08) | rgba(118, 118, 128, 0.18) | Subtle row hover wash |
| --separator-non-opaque | rgba(0, 0, 0, 0.10) | rgba(255, 255, 255, 0.14) | Pane boundaries, sticky table headers, menu groups |
| --separator-opaque | #C6C6C8 | #38383A | High-contrast hairline fallback |
| --bar-border | rgba(0, 0, 0, 0.14) | rgba(255, 255, 255, 0.15) | Toolbar bottom hairline |

### System Accents & Muted Semantic Tokens

Use full-saturation accents strictly for the single primary interactive control in view (active primary button, focus ring, enabled toggle, selected text). Everywhere else, use soft tinted washes or muted text tones.

| Token | Light | Dark | Usage |
| --- | --- | --- | --- |
| --accent-blue | #0088FF | #0091FF | Primary button fill, focus ring, active link/nav text |
| --accent-blue-tint | rgba(0, 122, 255, 0.14) | rgba(10, 132, 255, 0.16) | Tinted action buttons, selected table row wash |
| --accent-green | #34C759 | #30D158 | Active Toggle switch, 2xx HTTP status text (muted) |
| --accent-orange | #FF8D28 | #FF9230 | 4xx HTTP status text, modified indicator text |
| --accent-red | #FF383C | #FF4245 | Drop / Delete actions, 5xx HTTP status text |
| --accent-red-tint | rgba(255, 56, 60, 0.14) | rgba(255, 66, 69, 0.14) | Destructive tinted button background |
| --accent-teal | #00C3D0 | #00D2E0 | 3xx HTTP redirects, WebSocket / CONNECT accent |
| --accent-indigo | #6155F5 | #6D7CFF | Auto-rewrite / rule match highlight |
| --accent-purple | #CB30E0 | #DB34F2 | Mock response indicator text |

### HTTP Method & Status Coloring (No Pill Soup, No Dots)

Render HTTP methods (`GET`, `POST`, `PUT`, `PATCH`, `DELETE`) and status codes (`200`, `304`, `404`, `500`) as crisp, tabular monospace text with quiet semantic color, never inside rounded dot-badges or heavy colored pills:

- `GET` / `HEAD`: `--label-secondary` (neutral; avoids rainbow noise in history)
- `POST`: `--accent-blue`
- `PUT` / `PATCH`: `--accent-orange`
- `DELETE`: `--accent-red`
- `2xx`: `#248A3D` (Light) / `#30D158` (Dark)
- `3xx`: `#0071A4` (Light) / `#3CD3FE` (Dark)
- `4xx`: `#C95B00` (Light) / `#FF9230` (Dark)
- `5xx`: `#D70015` (Light) / `#FF4245` (Dark)

### Translucent Materials (Apple Chrome & Popover Glass)

Use backdrop blur strictly on floating or chrome layers (top toolbar, sidebar, popovers, context menus, sticky table headers), never on main text editors or dense scrolling tables.

```css
:root {
  --material-chrome-bg: rgba(255, 255, 255, 0.78);
  --material-popover-bg: rgba(255, 255, 255, 0.86);
  --material-blur: blur(24px) saturate(180%);
  --material-border: rgba(0, 0, 0, 0.08);
  --material-highlight: inset 0 0.5px 0 rgba(255, 255, 255, 0.75);
  --shadow-thumb: 0 1px 3px rgba(0, 0, 0, 0.12), 0 0.5px 1px rgba(0, 0, 0, 0.06);
  --shadow-popover: 0 10px 30px rgba(0, 0, 0, 0.12), 0 2px 8px rgba(0, 0, 0, 0.06);
  --shadow-sheet: 0 24px 64px rgba(0, 0, 0, 0.20), 0 4px 16px rgba(0, 0, 0, 0.08);
}

[data-theme="dark"] {
  --material-chrome-bg: rgba(28, 28, 30, 0.82);
  --material-popover-bg: rgba(36, 36, 38, 0.88);
  --material-blur: blur(24px) saturate(180%);
  --material-border: rgba(255, 255, 255, 0.12);
  --material-highlight: inset 0 0.5px 0 rgba(255, 255, 255, 0.14);
  --shadow-thumb: 0 1px 3px rgba(0, 0, 0, 0.36);
  --shadow-popover: 0 12px 36px rgba(0, 0, 0, 0.48), 0 2px 8px rgba(0, 0, 0, 0.28);
  --shadow-sheet: 0 28px 72px rgba(0, 0, 0, 0.62), 0 6px 20px rgba(0, 0, 0, 0.36);
}
```

## 4. Typography System

Follow Apple's Dynamic Type hierarchy, weight contrast, and tight optical letter-spacing, rendered through our approved `design-references` fonts (zero banned fonts from `AGENTS.md`).

### Font Registration (`src/styles/fonts.css`)

Copy the 5 static `.woff2` files from `/Users/renz/Documents/Personal Projects/design-references/FONTS/Image Future/Fonts-WOFF2/` into `src/assets/fonts/` along with the attribution notice, and register each weight explicitly so the browser never synthesizes faux bold or italic:

```css
@font-face {
  font-family: "Image Future";
  src: url("../assets/fonts/ImageFutureWeb-Regular.woff2") format("woff2");
  font-weight: 400;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: "Image Future";
  src: url("../assets/fonts/ImageFutureWeb-Italic.woff2") format("woff2");
  font-weight: 400;
  font-style: italic;
  font-display: swap;
}
@font-face {
  font-family: "Image Future";
  src: url("../assets/fonts/ImageFutureWeb-Medium.woff2") format("woff2");
  font-weight: 500;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: "Image Future";
  src: url("../assets/fonts/ImageFutureWeb-SemiBold.woff2") format("woff2");
  font-weight: 600;
  font-style: normal;
  font-display: swap;
}
@font-face {
  font-family: "Image Future";
  src: url("../assets/fonts/ImageFutureWeb-Bold.woff2") format("woff2");
  font-weight: 700;
  font-style: normal;
  font-display: swap;
}

:root {
  --font-ui: "Image Future", -apple-system, BlinkMacSystemFont, sans-serif;
  --font-mono: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
}
```

### Desktop Medium-DPI Type Scale (Adapted from Apple Dynamic Type)

| Role | Apple Reference | Size | Line Height | Weight | Tracking | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| View Title | Title 3 | 19px | 24px | 600 | -0.020em | Top view title in Settings or empty states |
| Section Headline | Headline | 15px | 20px | 600 | -0.015em | Inspector headers, sheet titles, rule group names |
| Body / Control | Subheadline | 13.5px | 19px | 400 / 500 | -0.010em | Primary labels, sidebar items, menu items, inputs |
| Dense Table / Action | Footnote | 13px | 18px | 400 / 500 | -0.006em | History rows, buttons, segmented controls |
| Column / Metadata | Caption 1 | 12px | 16px | 500 | 0 | Table column headers, subtitles, rule match summaries |
| Micro Label | Caption 2 | 11px | 14px | 500 | +0.010em | Keyboard shortcut hints, compact count readouts |
| Wire / Code | Mono | 12.5px | 19px | 400 | 0 | Raw HTTP, headers, JSON/HTML bodies, URLs |

Always apply `font-variant-numeric: tabular-nums` to flow IDs, status codes, byte sizes, durations (`ms`), ports, and timestamps so columns align cleanly without jitter while traffic streams.

## 5. Spacing, Geometry & Motion

- **Base grid**: `4px` increments (`4`, `8`, `12`, `16`, `20`, `24`). Keep horizontal pane padding at `16px` (`--space-4`) and dense toolbar/row padding at `8px` to `12px`.
- **Corner radii (Apple hierarchy adapted to desktop)**:
  - Full-bleed panes, split views, tables, editors: `0px` (never wrap panes in rounded cards)
  - Inputs, search bars, sidebar selected rows, menu item hover fills: `8px`
  - Context menus and popovers: `14px`
  - Modal sheets and dialogs: `20px`
  - Buttons, Segmented Controls, Toggles, search pill fields: `9999px` (Apple capsule geometry)
- **Motion**:
  - Fast hover/press feedback: `120ms ease-out`
  - Segmented thumb slide, Toggle switch, disclosure expand: `180ms cubic-bezier(0.2, 0.8, 0.2, 1)`
  - Popover / sheet entrance: `160ms cubic-bezier(0.16, 1, 0.3, 1)` (subtle `scale(0.98)` to `scale(1)` + opacity; never bouncy or sluggish)
  - Respect `prefers-reduced-motion: reduce`.

## 6. Anti-Slop Guardrails (Mandatory)

Every screen and component MUST pass these checks before merging:

1. **No card exhaustion**: Never wrap settings sections, rule rows, HTTP headers, or proxy stats inside stacked rounded cards or callout boxes. Use flat full-bleed sections, tonal background bands, and inset horizontal rows.
2. **No separator abuse**: Separate hierarchy with spacing and tonal contrast first. Allow `1px` hairlines (`--separator-non-opaque`) strictly on:
   - Resizable split-pane dividers
   - Bottom edge of the top toolbar and sticky table header
   - Distinct action groups inside a popover/context menu
   Do NOT draw borders around every table cell or rules between every adjacent form field.
3. **No dot status indicators**: Never render green, red, yellow, or blue dots inside pills, next to navigation tabs, or next to "Listening" / "Intercept" labels. State is communicated by plain Apple controls (Toggle switch, muted text like `Listening on 127.0.0.1:8080`, crisp monochrome icons, and clean tabular numbers).
4. **No pill/chip clutter in prose or tables**: Do not wrap methods, hosts, rule tags, or content-types in rounded colored chips. Use clean typography, weight, and muted text color.
5. **No emdashes in UI copy**: Keep copy terse and direct. Use colons, parentheses, or short phrases.

## 7. Frontend Component Structure & Architecture

Organize `src/` into four strict layers following `PRINCIPLES.md` (typed IPC isolated from UI, pure primitives decoupled from proxy features):

```text
src/
  assets/
    fonts/                     # ImageFutureWeb-*.woff2 + ATTRIBUTION.md
  styles/
    fonts.css                  # Explicit static @font-face declarations
    tokens.css                 # Light/Dark CSS variables, materials, shadows
    base.css                   # Reset, focus rings, tabular-nums, scrollbars
  ipc/                         # All Tauri invoke() and Channel streams (AppResult<T, IpcError>)
    client.ts                  # Typed invoke wrapper converting exceptions to AppResult
    proxy.ts                   # start/stop/status/config/CA commands
    flows.ts                   # subscribe_flows batched channel + query/detail commands
    intercept.ts               # subscribe_intercepts + resolve commands
    rules.ts                   # InterceptRule and RewriteRule CRUD + test match
  domain/                      # Pure TypeScript types, HTTP formatting, filter parsing (unit tested)
    types.ts                   # Branded FlowId, RuleId, discriminated unions
    httpFormat.ts              # Raw HTTP serializer/parser, byte/duration formatters
    ruleValidation.ts          # Client-side validation for regex, JSON pointers, ports
  components/
    primitives/                # Reusable Apple-styled low-level controls
      Button.tsx
      SegmentedControl.tsx
      Toggle.tsx
      TextField.tsx
      SearchField.tsx
      SelectMenu.tsx
      Popover.tsx
      ContextMenu.tsx
      EmptyState.tsx
      Icon.tsx                 # Thin 1.5px stroke monochrome SVG icons (SF Symbols geometry)
    layout/                    # Structural desktop chrome
      AppShell.tsx             # Sidebar + Toolbar + Content viewport
      SplitPane.tsx            # Horizontal/vertical drag-resizable pane divider
      PaneHeader.tsx           # 36px flat sub-header with title + SegmentedControl / actions
    http/                      # Shared HTTP inspection & editing components
      HttpMessageInspector.tsx # Raw / Headers / Body / Diff switcher + CodeMirror 6
      HeadersTable.tsx         # Editable/read-only key-value header list
      CodeEditor.tsx           # Thin CodeMirror 6 wrapper synced to --font-mono + theme tokens
  features/
    intercept/                 # Intercept workspace + queue strip + Forward/Drop controls
    history/                   # Virtualized flow table + filter bar + split inspector
    rules/                     # Interception Rules + Auto-Rewrite Rules + live rule tester
    settings/                  # Listener config, Root CA export, passthrough hosts, theme
  App.tsx
  main.tsx
```

### Component Authoring Rules

- **Primitives own aesthetics, features own state**: Components in `src/components/primitives/` never import from `src/ipc/` or `src/features/`. They take explicit typed props and forward refs/ARIA attributes cleanly.
- **One canonical control per job**: Never hand-style ad-hoc `<button>`, `<input>`, or `<select>` elements inside feature screens. Always compose from `primitives/`.
- **Co-locate CSS modules or scoped stylesheets**: Each primitive uses CSS custom properties from `tokens.css` directly (zero hardcoded hex colors inside components).
- **Keyboard-first interactions**: Every interactive primitive has a crisp Apple-style focus ring (`0 0 0 3px var(--accent-blue-tint)` on `:focus-visible`) and full keyboard navigation.

## 8. Core Component Specifications

Exact proportions adapted from the decoded `.fig` symbols to desktop medium DPI:

### `Button`

- **Shape**: Capsule (`border-radius: 9999px`).
- **Sizes**:
  - `sm`: height `28px`, padding `0 11px`, font `13px` weight `500`, icon `14px`, gap `5px` (matches `.fig` `49x28` Small button).
  - `md`: height `32px`, padding `0 14px`, font `13.5px` weight `500`, icon `15px`, gap `6px` (desktop-tuned from `.fig` `34px` Medium button).
  - `icon`: square `28x28px` or `32x32px`, `border-radius: 9999px`.
- **Variants**:
  - `prominent`: background `--accent-blue`, text `#FFFFFF`. Use for at most one primary CTA per toolbar (for example `Forward`).
  - `tinted`: background `--accent-blue-tint`, text `--accent-blue`.
  - `bordered` (default): background `--fill-tertiary`, hover `--fill-secondary`, text `--label-primary`.
  - `borderless`: transparent background, hover `--fill-quaternary`, text `--label-primary`.
  - `destructive`: background `--accent-red-tint`, hover `rgba(255,56,60,0.22)`, text `--accent-red`.

### `SegmentedControl`

- **Track**: height `28px` (`sm`) or `32px` (`md`), padding `2px`, background `--fill-tertiary`, `border-radius: 9999px`.
- **Item**: flex-1 or compact padding `0 12px`, `12.5px` weight `500`, inactive text `--label-secondary`, active text `--label-primary`.
- **Selected thumb**: background `#FFFFFF` (Light) / `rgba(255, 255, 255, 0.22)` (Dark), `border-radius: 9999px`, shadow `--shadow-thumb`, smooth `180ms` position transition.
- **Usage**: `Raw | Headers | Body | Diff`, `Request | Response`, `Interception | Auto-Rewrite`.

### `Toggle`

- **Dimensions**: `38x22px` capsule track (`padding: 2px`), `18x18px` white thumb with `--shadow-thumb` (scaled proportionally from `.fig` `64x28`).
- **States**: Off track `--label-tertiary`; On track `--accent-green` (`#34C759` / `#30D158`); disabled opacity `0.45`.
- **Usage**: Global `Intercept` switch in top toolbar, per-rule enable switch, settings booleans.

### `TextField` & `SearchField`

- **Height**: `30px` (toolbar/filter) or `34px` (form).
- **Surface**: background `--fill-tertiary`, focused background `--bg-primary` with `1px solid var(--accent-blue)` and `0 0 0 3px var(--accent-blue-tint)`.
- **Radius**: `8px` for form fields; `9999px` capsule for toolbar `SearchField` with leading monochrome magnifying glass (`14px`) and trailing clear button when non-empty.

### `Popover` & `ContextMenu`

- **Surface**: background `--material-popover-bg`, `backdrop-filter: var(--material-blur)`, `1px solid var(--material-border)`, inner `--material-highlight`, shadow `--shadow-popover`, `border-radius: 14px`, padding `6px`.
- **Menu row**: height `30px`, padding `0 10px`, `border-radius: 8px`, font `13px`, hover fill `--accent-blue` with `#FFFFFF` text (classic macOS/iPadOS selection) or subtle `--fill-quaternary` for non-destructive option pickers.
- **Section title**: `11.5px` weight `500`, `--label-secondary`, padding `6px 10px 4px`.

### `AppShell` (macOS / iPadOS Pro Window)

- **Left Sidebar (`210px`, collapsible via `Cmd+\\`)**:
  - Top `38px` reserved for macOS window traffic lights (`data-tauri-drag-region`).
  - Background `--bg-sidebar-active` (drops to `--bg-sidebar-inactive` on window blur).
  - Four flat navigation rows (`32px` height, `8px` radius, `10px` horizontal padding, `8px` icon-label gap):
    - `Intercept` (shows plain tabular pending count on the right when > 0, no dot or pill)
    - `History`
    - `Rules`
    - `Settings`
  - Bottom footer pinned quietly to the sidebar: proxy listen address (`127.0.0.1:8080`) and compact `Start` / `Stop` borderless action. No glowing dot, no card container.
- **Top Window Toolbar (`44px`, `data-tauri-drag-region`)**:
  - Translucent `--material-chrome-bg` with `--material-blur` and single bottom `--bar-border` hairline.
  - Left: active view title (`15px`, weight `600`).
  - Center/Right: view-specific controls (for example global `Intercept` Toggle, `SearchField`, primary action).

### `VirtualFlowTable` (History)

- Powered by `@tanstack/react-virtual` with fixed `28px` row height so 50,000+ captured flows scroll at 60/120fps.
- Sticky `28px` column header (`--material-chrome-bg` + `--bar-border` bottom hairline): `#`, `Method`, `Host`, `Path`, `Status`, `Type`, `Size`, `Time`.
- Flat rows with zero vertical cell borders and zero horizontal row gridlines. Hover uses `--fill-quaternary`; selected row uses `--accent-blue-tint`; modified flows show a quiet italic or `M` text marker in the `#` column.
- Right-click opens `ContextMenu` (`Copy URL`, `Copy as cURL`, `Create Rewrite Rule`, `Create Intercept Rule`, `Delete Flow`).

### `HttpMessageInspector`

- `36px` `PaneHeader` containing:
  - Left: `Request` / `Response` title + metadata (`HTTP/2  200  1.4 KB  42 ms`).
  - Right: `SegmentedControl` (`Raw | Headers | Body | Diff`) and, when a flow was altered by rules or manual editing, a compact `Original | Modified` segmented switch.
- Full-bleed CodeMirror 6 surface beneath the header (`0px` radius, inherits `--bg-primary` and `--font-mono`, line numbers in `--label-tertiary`, syntax tokens mapped to muted Apple palette).

## 9. Screen Blueprints

1. **Intercept**:
   - Top toolbar: global `Intercept` Toggle, `Forward` (`prominent`), `Forward + Response` (`tinted`), `Drop` (`destructive`).
   - Thin horizontal queue strip (`32px`, shown only when 2+ flows are paused) listing paused flows as selectable flat tabs (`#142 POST /api/login`).
   - Full-bleed `HttpMessageInspector` in editable mode. When nothing is paused, show a calm `EmptyState` (`No intercepted traffic` + `Intercept is paused` or `Waiting for matching requests`).
2. **History**:
   - Filter bar (`38px`, `--bg-secondary` recessed strip): capsule `SearchField`, quiet method/status dropdowns, `Modified only` toggle button, `Clear` borderless button.
   - Vertical `SplitPane`: `VirtualFlowTable` on top (default 55%), side-by-side Request / Response `HttpMessageInspector` on bottom (45%, switchable to right-docked split on ultrawide windows).
3. **Rules**:
   - Top toolbar: `SegmentedControl` (`Interception Rules | Auto-Rewrite Rules`) + `New Rule` (`prominent`) + `Import / Export` menu.
   - Horizontal `SplitPane`: Left (`320px`) flat ordered list of rules with drag handle, rule name, 1-line summary, and inline `Toggle`. Right: full-bleed rule editor (Direction, Scope Conditions, Actions list) plus a collapsible bottom `Test Rule` bar.
4. **Settings**:
   - Centered readable column (`max-width: 680px`, generous `28px` vertical section spacing, zero cards):
     - **Proxy Listener**: Host, Port, Insecure Upstream TLS toggle, Max Capture Size.
     - **Root CA Certificate**: Subject/expiry text, `Export PEM`, `Export DER`, `Copy http://brp.local/cert`, `Regenerate CA` (`destructive`).
     - **TLS Passthrough**: Clean editable domain list (`*.apple.com`, cert-pinned hosts).
     - **Appearance**: `System | Light | Dark` `SegmentedControl`.

## 10. Keyboard Shortcuts & Accessibility

- `Cmd+I`: Toggle global Intercept on/off
- `Cmd+Enter`: Forward active intercepted flow
- `Cmd+Backspace`: Drop active intercepted flow
- `Cmd+K`: Focus History search/filter field
- `Cmd+1` .. `Cmd+4`: Switch between `Intercept`, `History`, `Rules`, `Settings`
- `Cmd+\\`: Toggle sidebar visibility
- `Up` / `Down`: Step through History rows or Rules list
- Every color pair meets WCAG AA contrast in both Light and Dark themes, and all custom controls expose proper ARIA roles (`tablist`, `switch`, `menu`, `grid`).
