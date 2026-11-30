// The diagram's zoom: the steps the toolbar's buttons go through, and the range
// every other change keeps to.

/** The zooms the buttons step through, from the least to the greatest. */
export const ZOOMS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4];

/**
 * `value` within the steps' range, or 1 when it is no number, as a stored
 * value may be.
 *
 * @param {unknown} value
 * @returns {number}
 */
export function clampZoom(value) {
  if (typeof value !== "number" || !Number.isFinite(value)) return 1;
  return Math.min(Math.max(value, ZOOMS[0]), ZOOMS.at(-1));
}

/**
 * The step after `zoom` in `direction`, 1 for in and -1 for out, or the last
 * step on that side. It compares whole percents, as the label shows them, so
 * that a step always changes the label.
 *
 * @param {number} zoom
 * @param {1 | -1} direction
 * @returns {number}
 */
export function stepZoom(zoom, direction) {
  const shown = Math.round(zoom * 100);
  return direction > 0
    ? (ZOOMS.find((step) => step * 100 > shown) ?? ZOOMS.at(-1))
    : (ZOOMS.findLast((step) => step * 100 < shown) ?? ZOOMS[0]);
}

/**
 * The zoom that shrinks a diagram `width` wide to `view`, or 1 when it is
 * narrower, within the steps' range.
 *
 * @param {number} view
 * @param {number} width
 * @returns {number}
 */
export function fitZoom(view, width) {
  return clampZoom(Math.min(1, view / width));
}
