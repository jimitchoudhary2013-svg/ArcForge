/** Red, green and blue, 0 to 255. */
export type Colour = [number, number, number];

/**
 * The main colour of a cover. The backend writes it into the file's name
 * ("…-3f7ac2.jpg"), so it is known before the picture has loaded.
 */
export function mainColour(path: string | null): Colour | null {
  const hex = path?.match(/-([0-9a-f]{6})\.jpg$/i)?.[1];
  if (!hex) return null;
  return [0, 2, 4].map((at) => parseInt(hex.slice(at, at + 2), 16)) as Colour;
}

export function css([red, green, blue]: Colour): string {
  return `rgb(${Math.round(red)} ${Math.round(green)} ${Math.round(blue)})`;
}

export function mix(from: Colour, to: Colour, share: number): Colour {
  return from.map((channel, at) => channel + (to[at] - channel) * share) as Colour;
}

function luminance(colour: Colour): number {
  const [red, green, blue] = colour.map((channel) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

export function contrast(a: Colour, b: Colour): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

const INK: Colour = [10, 13, 20];

function toHsl([red, green, blue]: Colour): [number, number, number] {
  const [r, g, b] = [red / 255, green / 255, blue / 255];
  const high = Math.max(r, g, b);
  const spread = high - Math.min(r, g, b);
  const lightness = high - spread / 2;
  if (spread === 0) return [0, 0, lightness];
  const hue =
    high === r ? ((g - b) / spread + 6) % 6 : high === g ? (b - r) / spread + 2 : (r - g) / spread + 4;
  return [hue * 60, spread / (1 - Math.abs(2 * lightness - 1)), lightness];
}

function fromHsl(hue: number, saturation: number, lightness: number): Colour {
  const reach = saturation * Math.min(lightness, 1 - lightness);
  return [0, 8, 4].map((offset) => {
    const step = (offset + hue / 30) % 12;
    return 255 * (lightness - reach * Math.max(-1, Math.min(step - 3, 9 - step, 1)));
  }) as Colour;
}

/**
 * A button in the game's own colour, bright enough to stand out on dark art and
 * with a label that is always readable. Brightening keeps the colour strong
 * instead of washing it out.
 */
export function tint(colour: Colour): { background: string; color: string } {
  const [hue, saturation, start] = toHsl(colour);
  let lightness = start;
  let background = colour;
  while (luminance(background) < 0.36 && lightness < 1) {
    lightness += 0.02;
    background = fromHsl(hue, saturation, Math.min(lightness, 1));
  }
  return { background: css(background), color: css(INK) };
}

/** Stable colours per title, so a game without a cover always looks the same. */
export function plainCover(title: string): string {
  let hash = 0;
  for (let i = 0; i < title.length; i += 1) {
    hash = (hash * 31 + title.charCodeAt(i)) % 360_000;
  }
  const hue = hash % 360;
  return `linear-gradient(160deg, hsl(${hue} 38% 34%), hsl(${(hue + 40) % 360} 44% 14%))`;
}
