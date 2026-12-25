// The styles a diagram is drawn in, and which of a style's two sets of colors
// suits the editor's theme.

/** The styles by their names in the bindings, the default first. */
export const STYLES = ["cards", "rails", "classic", "blueprint"];

/**
 * `value` when it names a style, or the default one: settings hold whatever
 * their reader typed.
 *
 * @param {unknown} value
 * @returns {string}
 */
export function knownStyle(value) {
  return STYLES.includes(value) ? value : STYLES[0];
}

/**
 * Whether `color`, an `rgb(…)` as a browser computes it, is nearer to black
 * than to white.
 *
 * @param {string} color
 * @returns {boolean}
 */
export function isDark(color) {
  const [red, green, blue] = color.match(/[\d.]+/g).map(Number);
  return red * 0.299 + green * 0.587 + blue * 0.114 < 128;
}
