# Icons

Every icon is an official SF Symbol, exported from macOS as a vector. The one exception is the sidebar button, which is our own drawing.

## Files

- `scripts/export-symbols.swift` lists each icon with its symbol name, canvas, point size and weight.
- `src/components/primitives/symbolOutlines.ts` holds the exported outlines. It is generated, so do not edit it.
- `src/components/primitives/Icon.tsx` draws them, plus the custom `sidebar` and `sidebarSolid`.

## Add or Change an Icon

1. Find the name in Apple's SF Symbols app.
2. Add or edit a row in `scripts/export-symbols.swift`.
3. Run `pnpm symbols` on a Mac.
4. Check it at device scale 1 beside `history`, `rules` and `settings`.

The script reads the outline through a private AppKit property, because macOS has no public vector export. Only the script does this. The app ships plain paths.

## Sizes

Point sizes are the ones SwiftUI uses, measured on macOS 27. The canvas and its button must both be even, or centering puts the icon on a half pixel.

| Canvas | Point size | Used for |
| --- | --- | --- |
| 40 | 36 | Empty states, filled, in the tertiary label color |
| 20 | 17 | Sidebar and toolbar |
| 16 | 13 | Search field and buttons in content |
| 12 | 10 to 12 | Check, popup chevrons, modified mark, close, disclosure |

## Symbols

| Icon | Symbol |
| --- | --- |
| Intercept | `pause.circle`, `pause.circle.fill` |
| History | `clock`, `clock.fill` |
| Repeater | `repeat.circle`, `repeat.circle.fill` |
| Rules | `switch.2` |
| Settings | `gearshape`, `gearshape.fill` |
| Filter | `line.3.horizontal.decrease` |
| More | `ellipsis` |
| Turn Intercept on, off | `play.fill`, `pause.fill` |
| Add, remove | `plus`, `minus` |
| Repeater history | `chevron.left`, `chevron.right` |
| Search, clear | `magnifyingglass`, `xmark.circle.fill` |
| Close | `xmark` |
| Modified | `pencil` |
| Selected option | `checkmark` |
| Disclosure, popup | `chevron.right`, `chevron.up.chevron.down` |

## Rules

- **Tones:** one, `currentColor`. The user picked white over SwiftUI's blue sidebar icons.
- **Selected state:** swap to the `.fill` symbol and make the label semibold. `switch.2` has no `.fill`, so Rules keeps its symbol.
- **No `size` or `weight` props.** Apple draws each size and weight differently, so a new size gets a new export.
- **Sidebar button:** custom, with its left panel filled while the sidebar is open.
- **The app icon** uses Mandar's 32x32 pixel-art crowned helm from `src/assets/logo/`, with generated app icons in `src-tauri/icons/`. `Mandar.icon` is the one macOS 26 and later show, and building it needs Xcode 26. Any other format gets a light plate around it there. The PNGs are for older versions.
- **License:** Apple allows SF Symbols only in software for Apple platforms. A Windows or Linux build needs a different set.
