# Mandar Design System & Component Guide (Native macOS)

This document defines the visual language, exact macOS design tokens, and frontend component architecture for Mandar. Every surface, control, and typographic proportion is modeled directly on native macOS (System Settings, Messages, and the extracted `design-appl/iOS and iPadOS 27 (Community) (Copy).fig` tokens), while strictly honoring `AGENTS.md` and `PRINCIPLES.md`.

## 1. Design Philosophy

If Apple built a lightweight local MITM proxy for macOS, it would feel calm, crisp, tactile, and indistinguishable from a first-party macOS utility:

- **Native macOS typography**: Authentic `SF Pro` (`-apple-system, "SF Pro Text", "SF Pro Display"`) for all UI chrome and the bundled `Ioskeley Mono` for HTTP wire text, headers, URLs, fingerprints, and tabular metrics.
- **Warm graphite, measured from System Settings**: Dark canvas `#252322`, sidebar `#2B2624`, grouped rows `#2C2A29`. Light canvas `#FFFFFF`, sidebar `#F1EFED`, grouped rows `#F4F3F2`.
- **Flat controls, glass toolbar**: Buttons, popups, fields and segments are flat fills with no outline, gradient or drop shadow. Only toolbar controls get the glass capsule and its hairline rim.
- **One blue per job**: Accent blue marks switches, an active filter, the default button and the focused selection. Nothing else.
- **Space, not lines**: No hairlines between rows, panes, sections or segments. Hierarchy comes from weight, tone and spacing. Scroll areas fade at their edge instead of ending in a line. The one exception is a single rule before a destructive menu item.
- **Native scale**: Sizes come from a real SwiftUI window measured on macOS 27, not from the web. Body text is 13px regular at 85% contrast.
- **Sharp at 1x**: Text must be crisp on a 1080p display. Keep WebKit's default font smoothing, which draws the same weight as SwiftUI. `antialiased` makes 13px text thin. Check screenshots at device scale 1, not only Retina.
- **Say it once**: No label repeats what the title, list or value already shows. Descriptions appear only where a setting has a consequence.
- **Zero visual slop**: No stacked card dashboards, no callout cards, no colored dot status indicators, no pill soup around HTTP methods/statuses, no redundant borders, and no emdashes.

## 2. Typography System (`SF Pro` & `Ioskeley Mono`)

`SF Pro` comes from macOS. `Ioskeley Mono` ships with the app as Regular, Italic and Bold (`src/assets/fonts/`, SIL Open Font License), with `SF Mono` as the fallback.

Code is colored by Shiki inside CodeMirror 6 (`shikiHighlighter.ts`). Its theme points at the `--syntax-*` tokens, so colors follow light and dark mode. Only text near the screen is colored, which keeps large bodies fast.

```css
:root {
  --font-ui: -apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro", system-ui, sans-serif;
  --font-display: -apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro", system-ui, sans-serif;
  --font-mono: "Ioskeley Mono", "SF Mono", ui-monospace, Menlo, Monaco, monospace;
}
```

### Type Scale

The scale is the SwiftUI one: `body` 13, `headline` 13 bold, `title3` 15, `subheadline` 11. No custom letter spacing.

| Role | Size / Line | Weight | Usage |
| --- | --- | --- | --- |
| Window title | 15 / 19 | 700 | Toolbar title |
| Empty state | 15 / 19 | 700 title, 400 message | Both in the secondary color, like `ContentUnavailableView` |
| Heading | 13 / 16 | 700 sections, 600 panes | Sections, pane titles, rule name |
| Body | 13 / 16 | 400, 600 for names | Rows, controls, menus, table cells |
| Caption | 11 / 14 | 400 | Row details, column headers, counts |
| Wire text | 12 / 18 mono | 400 | Raw HTTP, header names and values, JSON |

Lists lead with the name in semibold and put everything else in the secondary color, like a Messages conversation row.

Setting labels use sentence case. Buttons, menus and titles use Title Case. Apply `tabular-nums` to IDs, statuses, sizes, durations and ports.

## 3. Color

`src/styles/tokens.css` is the source of truth. The dark palette appears twice there (`dark` and `system`); keep both copies identical.

- Fills are translucent white or black over the warm canvas, so the same control works on the canvas, a group or a well.
- HTTP methods and 2xx / 3xx statuses use plain label colors. Only 4xx (soft amber) and 5xx or failures (soft coral) are tinted.
- Syntax colors are muted: soft blue names, soft green strings, soft amber numbers. Plain text stays plain.

## 4. Layout and Controls

### Edge lines

Every pane shares two lines: **boxes start 10px in** (`--inset-box`) and **text starts 20px in** (`--inset-text`). The 220px sidebar uses the same two, with labels at 46px. The toolbar is 52px tall and its centre line is the traffic lights' centre (`trafficLightPosition` in `tauri.conf.json`).

Added 2026-12-30:

- **Settings** is the one exception: its 720px column is centred in the pane. Inside the column the same two lines apply.
- **Wells and popovers** repeat the pair inside themselves: the box, then text 10px further in. Popover titles and messages sit on the text line.
- **Line numbers** are left-aligned on the text line, in the editor and in the diff.
- **Bare icons** align by their drawn shape, not their canvas.
- **Menus** stay 10px from the window edge (`WINDOW_EDGE_INSET_PX`).

### Controls

- **Heights**: 24px in content, 36px in the toolbar. The toolbar overrides `--control-height` and `--radius-control`, so primitives have no size prop.
- **Shapes**: 6px corners in content, capsules in the toolbar. Lists and wells use 8px corners, groups 10px.
- **Toolbar groups**: neighboring icon buttons share one glass capsule (`app-shell__toolbar-group`), as SwiftUI does.
- **Pointer**: the arrow everywhere. Buttons never show the web hand.
- **Switch**: 36x16px track, 21x14px thumb, blue when on.
- **Intercept switch**: the page title is the switch. White when off, muted green (`--accent-green`) when on, with a shimmer that wipes the new color across the text each way. Green is used nowhere else. A play / pause button at the trailing end of the toolbar does the same job and never moves: Drop and Forward appear before it. The empty state repeats it as `Turn On` or `Turn Off`.
- **Popup** (`SelectMenu`): `filled` in editors, `plain` (secondary value plus chevrons) at the end of a form row.
- **Segmented control**: a neutral segment that fills the height of its track. Never blue.
- **Toggle buttons** (`Aa`, `Regex`, `Pretty`): a normal button with `aria-pressed`.
- **Filters** live behind one toolbar button that turns blue while a filter is active.
- **Overflow**: rare actions (import, export, clear) live in the toolbar `MenuButton`.

### Patterns

- **Form rows** (`FormSection`, `FormGroup`, `FormRow`): label left, control right, 36px rows, no hairlines, border or shadow. Used for Settings, the rule editor, filters and test results. The group's own buttons sit below it, right-aligned. This is the only rounded container allowed in content.
- **Source list** (`SourceList.css`): 44px rows with a semibold name and a secondary detail line. Drag its trailing edge to resize. Intercept remembers the width.
- **Sidebar toggle**: a bare secondary icon with no background. It sits at the sidebar's trailing edge when open and beside the traffic lights when closed.
- **Sidebar**: proxy name, address and switch on top, then Intercept, History, Repeater, Rules, a gap, and Settings. The release channel and version sit at the bottom in tertiary caption text.
- **History table**: 24px striped rows under a 28px header. The host is in the primary color and the rest is secondary. Selection is solid blue while the table has focus and gray when it does not. Older flows load while scrolling, and the count reads `500+ flows` until the oldest is in. At the top the list is live; anywhere else the rows being read stay put.
- **Inspector**: keeps its tab and stays on screen while the next flow loads. No loading flash between flows.
- **Motion**: the window draws at the display's full refresh rate (`src-tauri/src/main_window.rs`), so keep each frame's work under 7ms.
- **Motion blur** (`src/components/motion/`): pages, tabs, flows, rules, menus, switches and the sidebar blur briefly and settle sharp (`useMotionBlur`). Fast scrolling blurs through one overlay (`ScrollMotionBlur`), and reading speed stays sharp. Mark a header that stays put in a scroller with `data-scroll-header`. Nothing is blurred at rest or while typing, and Reduce Motion turns it all off.
- **WebSocket flows** open a message list in the same table style, oldest first. It follows new messages while scrolled to the end. `Messages` and `Handshake` share one segmented control.
- **Repeater**: the target address sits in the toolbar like a browser's address field, with history arrows and Send beside it. Send turns into Cancel in place while a request is out. Tabs are 24px, with a neutral fill on the active one, and are named after their request until renamed. Problems with a request show in the response pane, not the status line. Requests sent from History stay in the background and add to a count in the sidebar until Repeater is opened.
- **Rule conditions** read as a sentence: `Host` `does not contain` `value`. Negation lives in the operator.
- **Rule order**: drag, Option+Up / Option+Down, or right-click.

### Browser impersonation (experimental)

Its own Settings section, off by default. The browser picker appears only while the switch is on, and "Match client" comes first.

### Liquid Glass (experimental)

A switch in Settings, off by default. Normal mode must look exactly the same with or without this code.

- **Window**: Tauri's `liquidGlassRegular`, the real `NSGlassEffectView` (macOS 26 and later, plain vibrancy before that). It needs `transparent` and `macOSPrivateApi`, and Apple rejects that private API in the Mac App Store.
- **Surfaces** (`src/styles/glass.css`): the sidebar is thinly tinted, the canvas stays 80% solid so requests remain readable. Popovers blur what is behind them.
- **Menus** (`src/ipc/nativeMenu.ts`): dropdowns, right-click and `More` open as real macOS menus, which bring Apple's own glass. The web menu is only the fallback.
- **Lens** (`GlassLens`): segmented controls and switches bend a live copy of their own content with an SVG displacement map. WebKit cannot refract what is behind an element. The switch is glass only while it moves.
- **WebKit traps**: move the lens with `transform` and the copy inside it with `left` or `top`. The other way round draws the copy off target. Give the filter a new ID when its size changes.
- **Never** use glass on rows, wells or text content.

### Icons

Official SF Symbols in the text color: outline by default, filled when their view is open. No colored tiles. Only the sidebar button is custom. `ICONS.md` lists the symbols and how to add one.

## 5. Mandatory Guardrails (`AGENTS.md`)

- Never use banned fonts (`Inter`, `Roboto`, `Geist`, etc.). Use native macOS `SF Pro`, and `Ioskeley Mono` for code only.
- Never use dot status indicators or circles inside pills/tabs/labels.
- Never use callout cards or shadow-heavy rounded card grids.
- Never abuse separators or draw borders around table cells.
- Never use emdashes (`—`) in UI copy.
