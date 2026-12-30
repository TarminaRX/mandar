# brpsuite Design System & Component Guide (Native macOS)

This document defines the visual language, exact macOS design tokens, and frontend component architecture for `brpsuite`. Every surface, control, and typographic proportion is modeled directly on native macOS (System Settings, Mail, Instruments, and the extracted `design-appl/iOS and iPadOS 27 (Community) (Copy).fig` tokens), while strictly honoring `AGENTS.md` and `PRINCIPLES.md`.

## 1. Design Philosophy

If Apple built a lightweight local MITM proxy for macOS, it would feel calm, crisp, tactile, and indistinguishable from a first-party macOS utility:

- **Native macOS typography**: Authentic `SF Pro` (`-apple-system, "SF Pro Text", "SF Pro Display"`) for all UI chrome and `SF Mono` (`"SF Mono", ui-monospace, Menlo, monospace`) for HTTP wire text, headers, URLs, fingerprints, and tabular metrics.
- **Warm graphite, measured from System Settings**: Dark canvas `#252322`, sidebar `#2B2624`, grouped rows `#2C2A29`. Light canvas `#FFFFFF`, sidebar `#F1EFED`, grouped rows `#F6F5F4`.
- **Flat controls, glass toolbar**: Buttons, popups, fields and segments are flat fills with no outline, gradient or drop shadow. Only toolbar controls get the glass capsule and its hairline rim.
- **One blue per job**: Accent blue marks switches, the active primary tab, the default button and the focused selection. Nothing else.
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

| Role | Size / Line | Weight | Usage |
| --- | --- | --- | --- |
| Empty state title | 17 / 22 | 600 | `No Traffic`, `Intercept Is Off` |
| Window title | 15 / 18 | 600 | Toolbar title |
| Body | 13 / 17 | 400, 600 for headings | Rows, controls, menus, table cells |
| Caption | 11 / 14 | 400 | Row descriptions, column headers, counts |
| Wire text | 12 / 18 mono | 400 | Raw HTTP, header names and values, JSON |

Setting labels use sentence case. Buttons, menus and titles use Title Case. Apply `tabular-nums` to IDs, statuses, sizes, durations and ports.

## 3. Color

`src/styles/tokens.css` is the source of truth. The dark palette appears twice there (`dark` and `system`); keep both copies identical.

- Fills are translucent white or black over the warm canvas, so the same control works on the canvas, a group or a well.
- HTTP methods and 2xx / 3xx statuses use plain label colors. Only 4xx (soft amber) and 5xx or failures (soft coral) are tinted.
- Syntax colors are muted: soft blue names, soft green strings, soft amber numbers. Plain text stays plain.

## 4. Layout and Controls

### Edge lines

Every pane shares two lines: **boxes start 10px in** (`--inset-box`) and **text starts 20px in** (`--inset-text`). The sidebar has its own: icons at 18px, labels at 45px, trailing items 18px from the edge. The toolbar is 50px tall and its centre line is the traffic lights' centre (`trafficLightPosition` in `tauri.conf.json`).

### Controls

- **Heights**: 24px in content, 30px in the toolbar. The toolbar overrides `--control-height` and `--control-radius`, so primitives have no size prop.
- **Shapes**: 6px rounded rectangles in content, capsules in the toolbar.
- **Switch**: 36x16px track, 21x13px thumb, blue when on.
- **Popup** (`SelectMenu`): `filled` in toolbars and editors, `plain` (value plus round chevron button) at the end of a form row.
- **Segmented control**: flat track, selected segment fills the full height. `accent="blue"` only for a view's primary tabs.
- **Toggle buttons** (`Modified`, `Aa`, `Regex`, `Pretty`): a normal button with `aria-pressed`.
- **Overflow**: rare actions (import, export, clear) live in the toolbar `MenuButton`.

### Patterns

- **Form rows** (`FormSection`, `FormGroup`, `FormRow`): label left, control right, inset hairlines, 10px radius, no border or shadow. Used for Settings, the rule editor and test results. The group's own buttons sit below it, right-aligned. This is the only rounded container allowed in content.
- **Source list** (`SourceList.css`): two-line rows for paused flows and rules.
- **Sidebar**: proxy name, address and switch on top, then Intercept, History, Rules, a gap, and Settings.
- **History table**: selection is solid blue while the table has focus and gray when it does not.
- **Rule conditions** read as a sentence: `Host` `does not contain` `value`. Negation lives in the operator.
- **Rule order**: drag, Option+Up / Option+Down, or right-click.

### Icons

Drawn in `Icon.tsx` on a 24-unit grid with round caps and joins. Default stroke is 1.9. Sidebar glyphs render at 14px with a 2.2 stroke, white on a 20px badge with a 5.5px radius. Empty states render at 40px with a 1.3 stroke. The gear is the one solid glyph, because an outlined gear fills in at 14px.

## 5. Mandatory Guardrails (`AGENTS.md`)

- Never use banned fonts (`Inter`, `Roboto`, `Geist`, etc.). Use native macOS `SF Pro` and `SF Mono`.
- Never use dot status indicators or circles inside pills/tabs/labels.
- Never use callout cards or shadow-heavy rounded card grids.
- Never abuse separators or draw borders around table cells.
- Never use emdashes (`—`) in UI copy.
