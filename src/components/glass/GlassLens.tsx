import { useId, type CSSProperties, type ReactElement, type ReactNode } from "react";
import { classNames } from "../primitives/classNames";
import { getLensMapUrl } from "./lensMap";
import "./GlassLens.css";

export interface GlassLensProps {
  readonly width: number;
  readonly height: number;
  readonly radius: number;
  readonly depth: number;
  readonly refraction: number;
  /** How far red and blue drift apart at the rim. Use 0 over solid colors, where the split shows as specks. */
  readonly dispersion: number;
  readonly className?: string;
  readonly style?: CSSProperties;
  readonly children: ReactNode;
}

interface ColorChannel {
  readonly name: string;
  readonly matrix: string;
  readonly dispersionSign: -1 | 0 | 1;
}

const COLOR_CHANNELS: readonly ColorChannel[] = [
  { name: "red", matrix: "1 0 0 0 0  0 0 0 0 0  0 0 0 0 0  0 0 0 1 0", dispersionSign: 1 },
  { name: "green", matrix: "0 0 0 0 0  0 1 0 0 0  0 0 0 0 0  0 0 0 1 0", dispersionSign: 0 },
  { name: "blue", matrix: "0 0 0 0 0  0 0 0 0 0  0 0 1 0 0  0 0 0 1 0", dispersionSign: -1 },
];

/** Bends its own children, because WebKit cannot apply an SVG filter to what is behind an element. */
export function GlassLens({
  width,
  height,
  radius,
  depth,
  refraction,
  dispersion,
  className,
  style,
  children,
}: GlassLensProps): ReactElement {
  const instanceId = useId().replace(/\W/g, "");
  // WebKit caches filter output by ID, so a new size needs a new ID.
  const filterId = `glass-lens-${instanceId}-${width}x${height}`;
  const lensMapUrl = getLensMapUrl({ width, height, radius, depth });

  return (
    <span className={classNames("glass-lens", className)} style={style} aria-hidden="true">
      {lensMapUrl !== null ? (
        <svg className="glass-lens__filter" width="0" height="0">
          <filter
            id={filterId}
            x="0"
            y="0"
            width={width}
            height={height}
            filterUnits="userSpaceOnUse"
            primitiveUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feImage
              href={lensMapUrl}
              x="0"
              y="0"
              width={width}
              height={height}
              preserveAspectRatio="none"
              result="lensMap"
            />
            {COLOR_CHANNELS.map((channel) => (
              <feDisplacementMap
                key={`${channel.name}-bend`}
                in="SourceGraphic"
                in2="lensMap"
                scale={refraction * 2 * (1 + dispersion * channel.dispersionSign)}
                xChannelSelector="R"
                yChannelSelector="G"
                result={`${channel.name}Bent`}
              />
            ))}
            {COLOR_CHANNELS.map((channel) => (
              <feColorMatrix
                key={`${channel.name}-split`}
                in={`${channel.name}Bent`}
                type="matrix"
                values={channel.matrix}
                result={channel.name}
              />
            ))}
            <feBlend in="red" in2="green" mode="screen" result="redGreen" />
            <feBlend in="redGreen" in2="blue" mode="screen" />
          </filter>
        </svg>
      ) : null}
      <span
        className="glass-lens__content"
        style={lensMapUrl !== null ? { filter: `url(#${filterId})` } : undefined}
      >
        <span className="glass-lens__clip">{children}</span>
      </span>
    </span>
  );
}
