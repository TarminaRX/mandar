# brpsuite Design System & Component Guide (Native macOS)

This document defines the visual language, exact macOS design tokens, and frontend component architecture for `brpsuite`. Every surface, control, and typographic proportion is modeled directly on native macOS (System Settings, Messages, and the extracted `design-appl/iOS and iPadOS 27 (Community) (Copy).fig` tokens), while strictly honoring `AGENTS.md` and `PRINCIPLES.md`.

## 1. Design Philosophy

If Apple built a lightweight local MITM proxy for macOS, it would feel calm, crisp, tactile, and indistinguishable from a first-party macOS utility:

- **Native macOS typography**: Authentic `SF Pro` (`-apple-system, "SF Pro Text", "SF Pro Display"`) for all UI chrome and `SF Mono` (`"SF Mono", ui-monospace, Menlo, monospace`) for HTTP wire text, headers, URLs, fingerprints, and tabular metrics.
- **Warm graphite, measured from System Settings**: Dark canvas `#252322`, sidebar `#2B2624`, grouped rows `#302E2D`. Light canvas `#FFFFFF`, sidebar `#F1EFED`, grouped rows `#F4F3F2`.
- **Flat controls, glass toolbar**: Buttons, popups, fields and segments are flat fills with no outline, gradient or drop shadow. Only toolbar controls get the glass capsule and its hairline rim.
- **One blue per job**: Accent blue marks switches, an active filter, the default button and the focused selection. Nothing else.
- **Space, not lines**: No hairlines between rows, panes, sections or segments. Hierarchy comes from weight, tone and spacing. Scroll areas fade at their edge instead of ending in a line. The one exception is a single rule before a destructive menu item.
- **Sharp at 1x**: Text must be crisp on a 1080p display. Body text is 15px medium at 96% contrast, never 13px regular. Check screenshots at device scale 1, not only Retina.
- **Say it once**: No label repeats what the title, list or value already shows. Descriptions appear only where a setting has a consequence.
- **Zero visual slop**: No stacked card dashboards, no callout cards, no colored dot status indicators, no pill soup around HTTP methods/statuses, no redundant borders, and no emdashes.

## 2. Typography System (`SF Pro` & `SF Mono`)

`SF Pro`, `SF Pro Display`, `SF Pro Text`, `SF Pro Rounded`, and `SF Mono` are installed locally in `~/Library/Fonts/` (and natively backed by macOS system fonts in WKWebView).

```css
:root {
  --font-ui: -apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro", system-ui, sans-serif;
  --font-display: -apple-system, BlinkMacSystemFont, "SF Pro Display", "SF Pro", system-ui, sans-serif;
  --font-mono: "SF Mono", ui-monospace, Menlo, Monaco, monospace;
}
```

### Type Scale

Desktop scale follows X: 15px body, 20px bold titles.

| Role | Size / Line | Weight | Usage |
| --- | --- | --- | --- |
| Empty state title | 22 / 28 | 700 | `No Traffic`, `Intercept Is Off` |
| Window title | 20 / 24 | 700 | Toolbar title |
| Heading | 17 / 22 | 600 | Sections, pane titles, rule name |
| Body | 15 / 20 | 500, 600 for names | Rows, controls, menus, table cells |
| Caption | 13 / 17 | 500 | Row details, column headers, counts |
| Wire text | 13 / 21 mono | 500 | Raw HTTP, header names and values, JSON |

Lists lead with the name in semibold and put everything else in the secondary color, like a Messages conversation row.

Setting labels use sentence case. Buttons, menus and titles use Title Case. Apply `tabular-nums` to IDs, statuses, sizes, durations and ports.

## 3. Color

`src/styles/tokens.css` is the source of truth. The dark palette appears twice there (`dark` and `system`); keep both copies identical.

- Fills are translucent white or black over the warm canvas, so the same control works on the canvas, a group or a well.
- HTTP methods and 2xx / 3xx statuses use plain label colors. Only 4xx (soft amber) and 5xx or failures (soft coral) are tinted.
- Syntax colors are muted: soft blue names, soft green strings, soft amber numbers. Plain text stays plain.

## 4. Layout and Controls

### Edge lines

Every pane shares two lines: **boxes start 14px in** (`--inset-box`) and **text starts 28px in** (`--inset-text`). The sidebar has its own: icons at 22px, 17px labels at 58px, trailing items 22px from the edge. The toolbar is 64px tall and its centre line is the traffic lights' centre (`trafficLightPosition` in `tauri.conf.json`).

Added 2026-12-30:

- **Settings** is the one exception: its 720px column is centred in the pane. Inside the column the same two lines apply.
- **Wells and popovers** repeat the pair inside themselves: the box, then text 14px further in. Popover titles and messages sit on the text line.
- **Line numbers** are left-aligned on the text line, in the editor and in the diff.
- **Bare icons** align by their drawn shape, not their canvas.
- **Menus** stay 14px from the window edge (`WINDOW_EDGE_INSET_PX`).

### Controls

- **Heights**: 32px in content, 38px in the toolbar. The toolbar overrides `--control-height`, so primitives have no size prop.
- **Shapes**: every control is a capsule. Lists and wells use 12px corners, groups 18px.
- **Switch**: 44x22px track, 27x18px thumb, blue when on.
- **Intercept switch**: the page title is the switch. White when off, muted green (`--accent-green`) when on, with a shimmer that wipes the new color across the text each way. Green is used nowhere else.
- **Popup** (`SelectMenu`): `filled` in editors, `plain` (secondary value plus chevrons) at the end of a form row.
- **Segmented control**: a neutral capsule inside a capsule track. Never blue.
- **Toggle buttons** (`Aa`, `Regex`, `Pretty`): a normal button with `aria-pressed`.
- **Filters** live behind one toolbar button that turns blue while a filter is active.
- **Overflow**: rare actions (import, export, clear) live in the toolbar `MenuButton`.

### Patterns

- **Form rows** (`FormSection`, `FormGroup`, `FormRow`): label left, control right, 46px rows, no hairlines, border or shadow. Used for Settings, the rule editor, filters and test results. The group's own buttons sit below it, right-aligned. This is the only rounded container allowed in content.
- **Source list** (`SourceList.css`): 60px rows with a semibold name and a secondary detail line.
- **Sidebar toggle**: a bare secondary icon with no background. It sits at the sidebar's trailing edge when open and beside the traffic lights when closed.
- **Sidebar**: proxy name, address and switch on top, then Intercept, History, Rules, a gap, and Settings.
- **History table**: host leads in semibold, 38px rows. Selection is solid blue while the table has focus and gray when it does not.
- **Rule conditions** read as a sentence: `Host` `does not contain` `value`. Negation lives in the operator.
- **Rule order**: drag, Option+Up / Option+Down, or right-click.

### Icons

Bare, single-color icons in the text color: outline by default, solid when their view is open. No colored tiles. Each is drawn at the exact size it is shown. `ICONS.md` holds the drawing rules.

## 5. Mandatory Guardrails (`AGENTS.md`)

- Never use banned fonts (`Inter`, `Roboto`, `Geist`, etc.). Use native macOS `SF Pro` and `SF Mono`.
- Never use dot status indicators or circles inside pills/tabs/labels.
- Never use callout cards or shadow-heavy rounded card grids.
- Never abuse separators or draw borders around table cells.
- Never use emdashes (`—`) in UI copy.
