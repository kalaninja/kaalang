// Whether the page draws the kaalang version a document's package uses: the one
// the bindings draw, as Cargo reads compatibility, so that before 1.0 a minor
// release breaks the language and a patch does not.

/** The major and minor of `version`, or null when it is none. */
function release(version) {
  const match = /^(\d+)\.(\d+)\.\d+/.exec(version);
  return match && [Number(match[1]), Number(match[2])];
}

/**
 * Why the page does not draw code that uses kaalang `used` with bindings that
 * draw kaalang `drawn`, or null when it does or either is unknown.
 *
 * @param {string | null} used
 * @param {string} drawn
 * @returns {string | null}
 */
export function unsupported(used, drawn) {
  const code = release(used ?? "");
  const plugin = release(drawn);
  if (code === null || plugin === null) return null;
  const order =
    code[0] - plugin[0] || (plugin[0] === 0 ? code[1] - plugin[1] : 0);
  if (order === 0) return null;
  const why = `This code uses kaalang ${used}, but this plugin supports kaalang ${plugin[0]}.${plugin[1]}.`;
  return order > 0
    ? `${why} Check for a newer version of the plugin.`
    : `${why} An earlier version of the plugin may support it.`;
}
