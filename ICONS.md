# Icons

## Origin

"More Apple, collabed with X/Twitter." Apple gives the geometry: true circles, soft corners, plain objects. X gives the behavior: bare white icons that turn solid when their view is open, at semibold weight. The user picked this over a blue active icon and over colored System Settings tiles. Weight and roundness come from the UI: regular 13px SF Pro labels and the SF Symbols beside them in native sidebars.

All icons live in `src/components/primitives/Icon.tsx`. Each has one canvas and always renders at that size.

## Rules

- **Canvas:** one unit is one display pixel. The main target is a 1x 1080p display.
- **Snapping:** outer edges sit on whole units, so a 1.5 stroke is centered 0.75 inside them. Solid edges sit on whole units.
- **Live area:** 18 of 20, with 1 unit clear on every side. Utility icons fill 1 to 2 units from the edge.
- **Weight:** 1.5 units at every size. The check and disclosure chevron are 1.75, because they are small and stand alone.
- **Ends and corners:** round caps and joins. Large corners 2.25 on the stroke centerline, 2.75 on solids. The sidebar panel uses 3.25 and 4.
- **Tones:** one, `currentColor`. No opacity layers.
- **Solid twins:** the outline's outer edge, filled, with details cut out using `evenodd`. Cuts are 1.7 to 2 units wide at 20 and 3.3 to 3.5 at 40.
- **Selected state:** swap to the solid twin and make the label semibold. Color does not change.

## Sizes

| Canvas | Used for |
| --- | --- |
| 40 | Empty states, always solid, in the tertiary label color |
| 20 | Sidebar, beside 13px labels, and toolbar buttons, 36px |
| 16 | Search field and buttons in content, 24px |
| 12 | Check, popup chevrons, modified mark, clear, disclosure |

`plus` has separate drawings at 20 and 16. The navigation icons have separate drawings at 20 and 40. The canvas and its button must both be even, or centering puts the icon on a half pixel.

## Pipeline

Lines, circles and capsules are written by hand. The octagon and gear come from this code (`npm i paper`):

```js
import paper from "paper";
paper.setup(new paper.Size(64, 64));
const round = (n) => +n.toFixed(2);

// Polygon with circular corners. Octagon: lo 1.75, hi 18.25, cut 5, radius 2.25. Solid: 1, 19, 5.5, 2.75. Large: 2, 38, 11, 5.
function rounded(points, radius) {
  const unit = (a, b) => {
    const length = Math.hypot(b[0] - a[0], b[1] - a[1]);
    return [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
  };
  let path = "";
  points.forEach((corner, i) => {
    const u = unit(corner, points[(i + points.length - 1) % points.length]);
    const w = unit(corner, points[(i + 1) % points.length]);
    const t = radius / Math.tan(Math.acos(u[0] * w[0] + u[1] * w[1]) / 2);
    const sweep = u[0] * w[1] - u[1] * w[0] < 0 ? 1 : 0;
    path += `${i ? "L" : "M"}${round(corner[0] + u[0] * t)} ${round(corner[1] + u[1] * t)}`;
    path += `A${radius} ${radius} 0 0 ${sweep} ${round(corner[0] + w[0] * t)} ${round(corner[1] + w[1] * t)}`;
  });
  return `${path}Z`;
}

// Eight soft teeth. Outline: outer 8.25, inner 6.6, hole 2.75. Solid: outer 9, inner 7.3, hole 2.5.
function gear(center, outer, inner, teeth = 8) {
  const points = Array.from({ length: 720 }, (_, i) => {
    const angle = (i / 720) * 2 * Math.PI;
    const tooth = 1 / (1 + Math.exp(-4.2 * (Math.cos(angle * teeth) + 0.08)));
    const radius = inner + (outer - inner) * tooth;
    return [center + radius * Math.sin(angle), center - radius * Math.cos(angle)];
  });
  const path = new paper.Path({ segments: points, closed: true });
  path.simplify(0.004);
  return path.pathData.replace(/-?\d+\.\d+/g, (n) => round(+n));
}
```

## Decisions

- **Intercept is an octagon with pause bars.** The app pauses requests. A circle would look like the History clock beside it.
- **Rules is two switches.** Rules are rows you turn on and off, and capsules fill well. Sliders have no body to fill.
- **Filter is three shrinking lines,** as in Messages. The button turns blue while a filter is active, so the icon needs no solid twin.
- **The sidebar button** shows its left panel filled while the sidebar is open.
- **The pencil is solid,** because an outlined pencil fills in at 12.
- **No `size` or `strokeWidth` props.** Scaling moves strokes off the pixel grid. A new size gets a new drawing.
- **The app icon** (the `b` mark) is the brand and is not part of this set.

## Neighbors

Render new icons beside `history`, `rules` and `settings`.
