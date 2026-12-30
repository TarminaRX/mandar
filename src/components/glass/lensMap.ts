export interface LensShape {
  readonly width: number;
  readonly height: number;
  readonly radius: number;
  readonly depth: number;
}

export interface LensOffset {
  readonly x: number;
  readonly y: number;
}

const NEUTRAL_OFFSET: LensOffset = { x: 0, y: 0 };
const NEUTRAL_CHANNEL = 128;
const CHANNEL_RANGE = 127;
const MAP_PIXEL_RATIO = 2;

const lensMapUrlsByShape = new Map<string, string>();

/** Returns how far a point looks toward the lens center, from 0 in the flat middle to 1 at the rim. */
export function computeLensOffset(pointX: number, pointY: number, shape: LensShape): LensOffset {
  const halfWidth = shape.width / 2;
  const halfHeight = shape.height / 2;
  const radius = Math.min(shape.radius, halfWidth, halfHeight);
  const fromCenterX = pointX - halfWidth;
  const fromCenterY = pointY - halfHeight;
  const cornerX = Math.abs(fromCenterX) - (halfWidth - radius);
  const cornerY = Math.abs(fromCenterY) - (halfHeight - radius);

  let normalX = 0;
  let normalY = 0;
  let distanceToRim: number;
  if (cornerX > 0 && cornerY > 0) {
    const cornerDistance = Math.hypot(cornerX, cornerY);
    normalX = cornerX / cornerDistance;
    normalY = cornerY / cornerDistance;
    distanceToRim = radius - cornerDistance;
  } else if (cornerX > cornerY) {
    normalX = 1;
    distanceToRim = radius - cornerX;
  } else {
    normalY = 1;
    distanceToRim = radius - cornerY;
  }

  if (distanceToRim < 0 || distanceToRim >= shape.depth) {
    return NEUTRAL_OFFSET;
  }

  const rimProgress = 1 - distanceToRim / shape.depth;
  const strength = 1 - Math.sqrt(1 - rimProgress * rimProgress);
  return {
    x: -Math.sign(fromCenterX) * normalX * strength,
    y: -Math.sign(fromCenterY) * normalY * strength,
  };
}

function encodeOffset(offset: number): number {
  return Math.round(NEUTRAL_CHANNEL + offset * CHANNEL_RANGE);
}

function drawLensMap(shape: LensShape): string | null {
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(shape.width * MAP_PIXEL_RATIO);
  canvas.height = Math.round(shape.height * MAP_PIXEL_RATIO);
  const context = canvas.getContext("2d");
  if (context === null || canvas.width === 0 || canvas.height === 0) {
    return null;
  }

  const image = context.createImageData(canvas.width, canvas.height);
  for (let row = 0; row < canvas.height; row += 1) {
    for (let column = 0; column < canvas.width; column += 1) {
      const pointX = (column + 0.5) / MAP_PIXEL_RATIO;
      const pointY = (row + 0.5) / MAP_PIXEL_RATIO;
      const offset = computeLensOffset(pointX, pointY, shape);
      const pixelStart = (row * canvas.width + column) * 4;
      image.data[pixelStart] = encodeOffset(offset.x);
      image.data[pixelStart + 1] = encodeOffset(offset.y);
      image.data[pixelStart + 2] = NEUTRAL_CHANNEL;
      image.data[pixelStart + 3] = 255;
    }
  }
  context.putImageData(image, 0, 0);
  return canvas.toDataURL("image/png");
}

export function getLensMapUrl(shape: LensShape): string | null {
  const shapeKey = `${shape.width}x${shape.height}r${shape.radius}d${shape.depth}`;
  const cachedUrl = lensMapUrlsByShape.get(shapeKey);
  if (cachedUrl !== undefined) {
    return cachedUrl;
  }

  const lensMapUrl = drawLensMap(shape);
  if (lensMapUrl !== null) {
    lensMapUrlsByShape.set(shapeKey, lensMapUrl);
  }
  return lensMapUrl;
}
