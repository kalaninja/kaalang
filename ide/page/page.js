// The page every supported IDE shows: the flow or the type at the editor's
// cursor, drawn again as the text is typed, and the ribbon of a clicked
// connection or merge.
// A host gives the text, the cursor, how the reader set diagrams to be drawn,
// where each text stands in the module tree, and what the editor's engine knows:
// the wires' types and the references to a type. It carries out what a click asks for and never touches the page's
// bindings.

import { Crash, createBindings } from "./bindings.js";
import { carry } from "./collapsed.js";
import {
  carryingAt,
  flowLinks,
  innermost,
  request,
  typeParts,
  wires,
} from "./hotspots.js";
import { isDark, knownStyle } from "./styles.js";
import { TypeContext } from "./type-context.js";
import { unsupported } from "./versions.js";
import { ZOOMS, clampZoom, fitZoom, stepZoom } from "./zoom.js";

/** How long typing pauses before the page draws again, in milliseconds. */
const PAUSE = 100;
/** The side of a cycle's collapse button, in the SVG's user units. */
const TOGGLE = 18;
/** How far a boundary's button stands inside its top left corner. */
const INSET = 6;
/** How much a wheel's pixel zooms: a mouse's notch, about 100, is about a step. */
const WHEEL = 0.002;
/**
 * How long changes pause before the page asks again for the cfg set and the
 * references, in milliseconds: an engine reports a burst of them as it
 * analyzes.
 */
export const SETTLE = 1000;

/**
 * @typedef {object} Host
 * @property {(message: object) => void} send Carries a message to the host.
 * @property {import('./bindings.js').Wasm} wasm Where the bindings' files are.
 */

/**
 * Starts the page in `root`. Messages are plain objects; positions count
 * UTF-16 code units of the text.
 *
 * From the host, which holds a hidden page's `document` and `changed` until
 * the page shows again, and then sends the latest of each:
 * - `{type: "document", uri, text?, cursor, waitForTarget?}` on opening a
 *   document, on every edit, and on every cursor move, `text` left out when
 *   the page has it since `ready`. A host that will answer
 *   `target` with a set can defer the first type drawing until then;
 * - `{type: "target", id, cfg, kaalang?}` in answer to `target`, with the
 *   version of the `kaalang` package the document's package depends on as
 *   Cargo resolved it, when the host knows one. The page draws no diagram for
 *   a version the bindings do not draw, and says why;
 * - `{type: "types", id, types}` in answer to `types`, at once or in parts:
 *   each offset answered maps to the type's text, or to `null` when the host
 *   learns none;
 * - `{type: "referrers", id, focus?: {place?}, files: [{uri, text, cfg, offsets, place?}]}`
 *   in answer to `referrers`: each file the engine finds references to the
 *   focus in, the focus's own included, read once, in the crate the engine
 *   reads it in, with the references' `offsets`. A `place` is where a text
 *   stands in the workspace's module tree, as `drawType` takes it. The focus
 *   draws in the cfg set of `target`. A host leaves a search unanswered only
 *   when it could not finish it: when the document no longer holds the text
 *   asked about, or another source changes during it, which it reports as
 *   `changed`. The page keeps the cards it has, and asks again after an edit
 *   of its own text and after `changed`;
 * - `{type: "changed"}` at once for any change but an edit of the document's
 *   own text the page sees, when the engine may answer `target` or `referrers`
 *   otherwise: it has analyzed more, another source or a manifest changed, or
 *   the document changed while the page was hidden;
 * - `{type: "view", view}` after `ready`: the view the page last sent, as
 *   sent, or nothing before it sent any;
 * - `{type: "session", session}` after `view`, before the document: the
 *   session a page last sent, as sent, or nothing once the host forgot it;
 * - `{type: "settings", style, theme}` after `ready`, before the document, and
 *   on every change: how diagrams are drawn, as the reader set it in the
 *   editor's settings. `style` is one of `STYLES`, and `theme` is `"light"` or
 *   `"dark"`, or `"auto"` for the colors that suit the page's background;
 *
 * To the host:
 * - `{type: "ready"}` once started;
 * - `{type: "reveal", uri, start, end}` to select a node's code. A reveal of
 *   the focus from a card in another file names that file as
 *   `origin: {uri, text}`, which a host checks is unchanged;
 * - `{type: "definition", uri, offset}` and `{type: "typeDefinition", uri, offset}`
 *   to run the editor's own go-to action in the document drawn. The editor's
 *   cursor moves to the target, and the diagram follows it. A go-to or reveal
 *   from a card in another file includes its drawn `text`. A wire's type
 *   definition includes `captures`, the offsets where blocks capture it, and,
 *   from the list of a ribbon's wires, the `name` of the one type wanted
 *   among those the wire's type names, as `Order` in `Vec<Order>`;
 * - `{type: "target", id, uri}` for the cfg set the editor's engine reads that
 *   document with, on a new document and once changes pause: edits of its
 *   text, and `changed`;
 * - `{type: "types", id, uri, offsets, captures}` for the types of the values
 *   bound at these offsets, as the editor's hover gives them, with each
 *   value's captures at the same position; each answer repeats `id`;
 * - `{type: "referrers", id, uri, offset, text}` for the references to the
 *   type named at this offset of that document while it holds `text`, as the
 *   editor's engine finds them;
 * - `{type: "back"}` and `{type: "forward"}` for a mouse's back and forward
 *   buttons, which go through the editor's own history;
 * - `{type: "drawn"}` once the diagram's place holds other content, for a host
 *   that composites the page itself and must repaint all of it;
 * - `{type: "view", view}` whenever the reader changes the view, for the host
 *   to keep across restarts as it is: an object only the page reads, as
 *   `{zoom}`, a number, or `"fit"` while each diagram shrinks to the view's
 *   width;
 * - `{type: "session", session}` once changes to the collapsed cycles pause,
 *   for the host to keep as it is at least while the diagram stays open, since
 *   an IDE starts the page again when it moves the diagram into another window:
 *   an object only the page reads, which a restart forgets.
 *
 * A host colors the page with the `--vscode-*` variables `page.css` reads, as a
 * VS Code webview sets them. A diagram takes its colors from its style.
 *
 * @param {HTMLElement} root
 * @param {Host} host
 * @returns {(message: object) => void} Takes a message from the host.
 */
export function start(root, host) {
  root.classList.add("kaalang-page");
  root.innerHTML = `
    <div class="kaalang-toolbar">
      <button type="button" class="kaalang-collapse-all" disabled>Collapse all</button>
      <button type="button" class="kaalang-expand-all" disabled>Expand all</button>
      <button type="button" class="kaalang-zoom-out" title="Zoom out" aria-label="Zoom out">−</button>
      <button type="button" class="kaalang-zoom-reset" title="Reset zoom">100%</button>
      <button type="button" class="kaalang-zoom-in" title="Zoom in" aria-label="Zoom in">+</button>
      <button type="button" class="kaalang-zoom-fit" title="Shrink each diagram to the view's width" aria-pressed="true">Fit width</button>
    </div>
    <p class="kaalang-banner" role="status" hidden></p>
    <div class="kaalang-diagram"></div>`;
  const collapseAll = root.querySelector(".kaalang-collapse-all");
  const expandAll = root.querySelector(".kaalang-expand-all");
  const zoomOut = root.querySelector(".kaalang-zoom-out");
  const zoomReset = root.querySelector(".kaalang-zoom-reset");
  const zoomIn = root.querySelector(".kaalang-zoom-in");
  const zoomFit = root.querySelector(".kaalang-zoom-fit");
  const banner = root.querySelector(".kaalang-banner");
  const diagram = root.querySelector(".kaalang-diagram");
  const bindings = createBindings(host.wasm);

  const state = {
    uri: "",
    text: "",
    cursor: 0,
    cfg: "",
    /** The kaalang version the document's package uses, null when unknown. */
    kaalang: null,
    waitingForTarget: false,
    /**
     * What the cursor was last in, by its path in the file. Until then the
     * first flow is drawn, or the first type in a file without flows.
     */
    declared: null,
  };
  /** How the reader set diagrams to be drawn. */
  let settings = { style: knownStyle(), theme: "auto" };
  /**
   * Where the collapsed cycles start in each document that has one, in the
   * text last seen there, which each edit carries them through.
   */
  const collapsed = new Map();
  const folded = () => collapsed.get(state.uri)?.positions ?? [];
  let remembering;
  /** Hands the host the collapsed cycles once changes pause. */
  function remember() {
    clearTimeout(remembering);
    remembering = setTimeout(
      () =>
        host.send({ type: "session", session: { collapsed: [...collapsed] } }),
      PAUSE,
    );
  }
  /** References and module paths belong to one type in one source snapshot. */
  let type = null;
  /** What the diagram on screen was drawn from. */
  let drawn = null;
  /** The kaalang version the bindings draw, once asked. */
  let draws = null;
  /** Counts updates, so that an answer an update has overtaken is dropped. */
  let generation = 0;
  let timer;
  let drawing = false;
  /** The latest question for the cfg set: only its answer counts. */
  let target = 0;
  /** Whether the pause after changes ends with the references asked again. */
  let refresh = false;
  let settling;

  function askTarget() {
    // Before any document there is nothing to read with a set.
    if (state.uri) host.send({ type: "target", id: ++target, uri: state.uri });
  }

  /** Asks again once changes pause; `changed` asks for the references too. */
  function settle(changed) {
    refresh ||= changed;
    clearTimeout(settling);
    settling = setTimeout(() => {
      askTarget();
      if (refresh) type?.refresh(host, state.text);
      refresh = false;
    }, SETTLE);
  }

  function schedule(delay) {
    ++generation;
    clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      if (!drawing) {
        void update();
      }
    }, delay);
  }

  function onDark() {
    if (["light", "dark"].includes(settings.theme)) {
      return settings.theme === "dark";
    }
    return isDark(getComputedStyle(root).backgroundColor);
  }

  async function update() {
    drawing = true;
    const current = generation;
    const { text, cfg, cursor } = state;
    const cycles = folded();
    const { style } = settings;
    const dark = onDark();
    // After an edit the cursor is most likely in what it showed: the drawing
    // reads the declarations from its own parse, and draws again if not.
    const guessed =
      state.declared !== null &&
      !state.waitingForTarget &&
      !bindings.knows(text, cfg);
    let shown = state.declared;
    /** Whether the cursor is elsewhere than the guess drew, which it follows. */
    async function moved() {
      const declared = await bindings.declaredAt(text, cfg, cursor);
      if (current !== generation || declared === null) return false;
      state.declared = declared;
      // A repeated path draws the flow at its old position, so that must hold too.
      if (
        declared.type === shown.type &&
        declared.path === shown.path &&
        declared.flow === shown.flow
      ) {
        shown = declared;
        return false;
      }
      schedule(0);
      return true;
    }
    try {
      if (state.kaalang !== null) {
        draws ??= await bindings.version();
        if (current !== generation) return;
        const why = unsupported(state.kaalang, draws);
        if (why !== null) {
          collapseAll.disabled = expandAll.disabled = true;
          drawn = null;
          const note = document.createElement("p");
          note.className = "kaalang-empty";
          note.setAttribute("role", "status");
          note.textContent = why;
          redraw("");
          diagram.append(note);
          show(null);
          return;
        }
      }
      if (!guessed) {
        const declared = await bindings.declaredAt(text, cfg, cursor);
        if (current !== generation) {
          return;
        }
        // The first target can uncover a type hidden in the default cfg.
        if (state.waitingForTarget && declared?.flow === undefined) return;
        if (declared !== null) {
          state.declared = declared;
        }
      }
      shown = state.declared ??
        (await bindings.first(text, cfg)) ?? { flow: 0 };
      if (current !== generation) {
        return;
      }
      if (shown.type !== type?.path) {
        type = shown.type === undefined ? null : new TypeContext(shown.type);
      }
      const version = type?.version;
      const same =
        drawn?.text === text &&
        drawn.cfg === cfg &&
        drawn.shown.flow === shown.flow &&
        drawn.shown.path === shown.path &&
        drawn.shown.type === shown.type &&
        drawn.cycles.join() === cycles.join() &&
        drawn.type === type &&
        drawn.version === version;
      if (same && drawn.style === style && drawn.dark === dark) {
        type?.unchanged(host);
        show(null);
        return;
      }
      let uris = [state.uri];
      let texts;
      let result;
      if (shown.type === undefined) {
        result = await bindings.drawFlow(
          text,
          cfg,
          shown.flow,
          cycles,
          shown.path,
          style,
          dark,
        );
        if (result) result.hotspots = flowLinks(result.hotspots, text);
      } else {
        const context = type.sources(state.uri, text);
        uris = context.uris;
        texts = context.texts;
        result = await bindings.drawType(
          text,
          cfg,
          shown.type,
          JSON.stringify(context.context),
          style,
          dark,
        );
      }
      if (current !== generation) {
        return;
      }
      if (result === null && state.declared !== null) {
        // What the cursor was last in is gone: the first declaration stands in.
        state.declared = null;
        schedule(0);
        return;
      }
      if (guessed && ((await moved()) || current !== generation)) return;
      if (result?.cards) {
        type.ask(host, uris[0], result.cards[0].start, text);
        const ready = type.canPublish();
        // Another look on the drawing on screen waits for no references.
        if (current !== generation || !(ready || same)) return;
      }
      // A type's diagram has no cycle to collapse.
      collapseAll.hidden = expandAll.hidden = shown.type !== undefined;
      let outlines = new Map();
      let measured = true;
      if (result === null) {
        redraw('<p class="kaalang-empty">Nothing to draw.</p>');
      } else {
        const focused = document.activeElement?.dataset.start ?? null;
        redraw(result.svg);
        diagram.classList.toggle("kaalang-dark", dark);
        const svg = diagram.querySelector("svg");
        outlines = outline(svg, result.hotspots);
        measured = measureFieldText(svg, outlines);
        if (!result.cards) addToggles(svg, result.hotspots, focused);
      }
      const drawable = result?.cycles ?? [];
      collapseAll.disabled = drawable.every((at) => cycles.includes(at));
      expandAll.disabled = !drawable.some((at) => cycles.includes(at));
      drawn = {
        text,
        cfg,
        shown,
        type,
        cycles,
        version,
        style,
        dark,
        drawable,
        hotspots: result?.hotspots ?? [],
        wires: result?.wires ?? [],
        cards: result?.cards,
        uris,
        texts,
        outlines,
        measured,
      };
      show(null);
    } catch (error) {
      if (current !== generation) {
        return;
      }
      // A guess that does not draw leaves the text's declarations unread;
      // their parse error, if any, is the one to show.
      if (guessed && !(error instanceof Crash)) {
        const elsewhere = await moved().catch(() => false);
        if (elsewhere || current !== generation) return;
      }
      if (!drawn) redraw("");
      show(
        error instanceof Crash
          ? `Internal error: ${error.message}. Edit the text to try again.`
          : error.message,
      );
    } finally {
      drawing = false;
      // If typing paused while the worker was busy, draw just the latest text.
      if (current !== generation && timer === undefined) {
        void update();
      }
    }
  }

  /**
   * Puts `html` in place of the diagram, closing the list and the outlines
   * that belonged to the last one, even if they came after the update began.
   * The diagram's own ground fills the view around it.
   */
  function redraw(html) {
    close();
    highlight([]);
    diagram.innerHTML = html;
    const ground = diagram.querySelector(":scope > svg > rect");
    diagram.style.setProperty(
      "--kaalang-ground",
      ground?.getAttribute("fill") ?? null,
    );
    resize();
  }

  /** How large the diagram shows, relative to its own size. */
  let zoom = 1;
  /** Whether each diagram shrinks to the view's width, until the reader zooms. */
  let fit = true;

  /**
   * Sizes the diagram on screen at `zoom`, or at the fit of its width, since
   * it draws in its own units, shows the zoom, and tells the host it drew.
   */
  function resize() {
    const svg = diagram.querySelector(":scope > svg");
    if (svg !== null) {
      const { width, height } = svg.viewBox.baseVal;
      // A hidden view has no width; it fits once shown.
      if (fit && diagram.clientWidth > 0) {
        zoom = fitZoom(diagram.clientWidth, width);
      }
      svg.style.width = `${width * zoom}px`;
      svg.style.height = `${height * zoom}px`;
    }
    zoomReset.textContent = `${Math.round(zoom * 100)}%`;
    zoomOut.disabled = zoom <= ZOOMS[0];
    zoomIn.disabled = zoom >= ZOOMS.at(-1);
    zoomFit.setAttribute("aria-pressed", String(fit));
    host.send({ type: "drawn" });
  }

  new ResizeObserver(() => {
    if (fit) resize();
    // No transition runs in a hidden view, so a shown one may have a new theme.
    if (drawn !== null && drawn.dark !== onDark()) restyle();
  }).observe(diagram);

  /**
   * Zooms to `next` and ends the fit, keeping in place the point of the
   * diagram under `anchor`, a pointer event, or at the middle of the view
   * without one.
   */
  function setZoom(next, anchor) {
    next = clampZoom(next);
    if (!fit && next === zoom) return;
    const box = diagram.getBoundingClientRect();
    // Read before the resize, which clamps them to a smaller diagram.
    const { scrollLeft, scrollTop } = diagram;
    const x = anchor ? anchor.clientX - box.left : diagram.clientWidth / 2;
    const y = anchor ? anchor.clientY - box.top : diagram.clientHeight / 2;
    const ratio = next / zoom;
    zoom = next;
    fit = false;
    // A list stands where its wires were.
    close();
    resize();
    diagram.scrollLeft = (scrollLeft + x) * ratio - x;
    diagram.scrollTop = (scrollTop + y) * ratio - y;
    keep();
  }

  /** Draws what is on screen in a new style or theme. */
  function restyle() {
    // Before any document there is nothing to draw.
    if (state.uri) schedule(0);
  }

  function keep() {
    host.send({ type: "view", view: { zoom: fit ? "fit" : zoom } });
  }

  // `page.css` gives the background a transition, whose end tells of a new
  // theme in every host.
  root.addEventListener("transitionend", (event) => {
    if (event.target === root) restyle();
  });

  zoomOut.addEventListener("click", () => setZoom(stepZoom(zoom, -1)));
  zoomReset.addEventListener("click", () => setZoom(1));
  zoomIn.addEventListener("click", () => setZoom(stepZoom(zoom, 1)));
  // Turned off, the fit leaves the zoom it reached.
  zoomFit.addEventListener("click", () => {
    fit = !fit;
    close();
    resize();
    keep();
  });

  /** Shows `message` over the last diagram, dimmed, or clears it. */
  function show(message) {
    banner.hidden = message === null;
    banner.textContent = message ?? "";
    root.classList.toggle("kaalang-stale", message !== null);
  }

  /**
   * Collapses the cycles of the diagram on screen that start at `positions`
   * and expands its others, while it shows the current text; whether it did.
   */
  function fold(positions) {
    if (drawn?.text !== state.text) return false;
    const kept = folded().filter((at) => !drawn.drawable.includes(at));
    const all = [...new Set([...kept, ...positions])].sort((a, b) => a - b);
    if (all.length > 0) {
      collapsed.set(state.uri, { text: state.text, positions: all });
    } else {
      collapsed.delete(state.uri);
    }
    remember();
    schedule(0);
    return true;
  }

  collapseAll.addEventListener("click", () => fold(drawn?.drawable ?? []));
  expandAll.addEventListener("click", () => fold([]));

  /** The cycle whose button was pressed, to focus its new one once drawn. */
  let pressed = null;

  /**
   * Adds a button to each cycle of `svg` that collapses or expands it, on the
   * left of its shape, where nothing else is drawn: over the loop marker of a
   * collapsed cycle or a for-entry, and in a boundary's top left corner, which
   * its back edge leaves free. The keyboard stays on the button of the cycle at
   * `focused`, or goes to the pressed one's, which may have moved out of view.
   */
  function addToggles(svg, hotspots, focused) {
    const group = document.createElementNS(svg.namespaceURI, "g");
    // In the color of a cycle's caption, legible on the diagram's ground.
    group.setAttribute("class", "kaalang-toggles cycle-caption");
    for (const spot of hotspots.filter((spot) => spot.kind === "cycle")) {
      const [x, y] = spot.marker
        ? [spot.marker[0] - TOGGLE / 2, spot.marker[1] - TOGGLE / 2]
        : [spot.left + INSET, spot.top + INSET];
      const place = document.createElementNS(svg.namespaceURI, "foreignObject");
      place.setAttribute("x", x);
      place.setAttribute("y", y);
      place.setAttribute("width", TOGGLE);
      place.setAttribute("height", TOGGLE);
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.textContent = spot.collapsed ? "+" : "−";
      toggle.title = `${spot.collapsed ? "Expand" : "Collapse"} ${spot.description}`;
      toggle.setAttribute("aria-label", toggle.title);
      toggle.setAttribute("aria-expanded", String(!spot.collapsed));
      toggle.dataset.start = spot.start;
      toggle.addEventListener("click", (event) => {
        event.stopPropagation();
        const others = folded().filter((at) => at !== spot.start);
        if (fold(spot.collapsed ? others : [...others, spot.start])) {
          pressed = spot.start;
        }
      });
      place.append(toggle);
      group.append(place);
    }
    svg.append(group);
    group.style.color = getComputedStyle(group).fill;
    // The drawing replaced the button the keyboard was on.
    const start = pressed ?? focused;
    if (start !== null && document.hasFocus()) {
      group
        .querySelector(`[data-start="${start}"]`)
        ?.focus({ preventScroll: pressed === null });
    }
    pressed = null;
  }

  /**
   * The hotspots a pointer event lands on, while the diagram on screen shows
   * the current text: the ranges of an older text would lead astray. Under the
   * modifier, the place a click leads to; without, those whose ribbons a click
   * lists.
   */
  function targets(event, navigate) {
    const svg = diagram.querySelector("svg");
    if (svg === null || drawn?.text !== state.text || drawn.cfg !== state.cfg) {
      return [];
    }
    // A retained editor tab can receive its drawing while hidden.
    if (!drawn.measured) drawn.measured = measureFieldText(svg, drawn.outlines);
    const { x, y } = new DOMPoint(event.clientX, event.clientY).matrixTransform(
      svg.getScreenCTM().inverse(),
    );
    if (!navigate) {
      return carryingAt(drawn.hotspots, x, y);
    }
    const place = innermost(drawn.hotspots, x, y);
    return place === null ? [] : [place];
  }

  /**
   * Adds an outline for each hotspot to `svg`, in the hotspots' order, and
   * returns each by its hotspot. Each stays hidden until the pointer is on it,
   * as an editor underlines a link.
   */
  function outline(svg, hotspots) {
    const group = document.createElementNS(svg.namespaceURI, "g");
    group.setAttribute("class", "kaalang-hotspots");
    const outlines = new Map();
    for (const hotspot of hotspots) {
      const rect = document.createElementNS(svg.namespaceURI, "rect");
      rect.setAttribute("x", hotspot.left);
      rect.setAttribute("y", hotspot.top);
      rect.setAttribute("width", hotspot.right - hotspot.left);
      rect.setAttribute("height", hotspot.bottom - hotspot.top);
      rect.dataset.kind = hotspot.kind;
      outlines.set(hotspot, rect);
      group.append(rect);
    }
    svg.append(group);
    return outlines;
  }

  /** The outlines on show. */
  let hovered = [];
  /** Shows the outlines of `hotspots`, and of no other. */
  function highlight(hotspots) {
    const rects = hotspots.map((hotspot) => drawn.outlines.get(hotspot));
    if (
      rects.length === hovered.length &&
      rects.every((rect, index) => rect === hovered[index])
    ) {
      return;
    }
    for (const rect of hovered) {
      rect.classList.remove("kaalang-hovered");
    }
    hovered = rects;
    for (const rect of hovered) {
      rect.classList.add("kaalang-hovered");
    }
    diagram.classList.toggle("kaalang-linking", hovered.length > 0);
  }

  /** The open list of the wires under a click. */
  let popup = null;
  /** Numbers the lists, so that types asked for one never fill a later one. */
  let listing = 0;
  /** The type cell of each wire listed, with the wire, by its binding's offset. */
  const typeCells = new Map();

  function close() {
    popup?.remove();
    popup = null;
    typeCells.clear();
  }

  /** Lists `listed` at the pointer of `event`, and asks the host for their types. */
  function open(listed, event) {
    close();
    const id = ++listing;
    const uri = drawn.uris[0];
    popup = document.createElement("div");
    popup.className = "kaalang-popup";
    popup.setAttribute("role", "dialog");
    popup.setAttribute("aria-label", "Wires");
    if (listed.length === 0) {
      popup.textContent = "No wires.";
    }
    for (const wire of listed) {
      const name = document.createElement("div");
      name.textContent = wire.name;
      const type = document.createElement("span");
      typeCells.set(wire.start, { cell: type, wire, uri });
      popup.append(name, type);
    }
    popup.addEventListener("pointermove", (event) =>
      popup.classList.toggle("kaalang-linking", navigating(event)),
    );
    // It grows away from the nearer edges, so that it stays in view.
    const { clientX: x, clientY: y } = event;
    if (x > innerWidth / 2) {
      popup.style.right = `${innerWidth - x}px`;
    } else {
      popup.style.left = `${x}px`;
    }
    if (y > innerHeight / 2) {
      popup.style.bottom = `${innerHeight - y}px`;
    } else {
      popup.style.top = `${y}px`;
    }
    root.append(popup);
    popup.tabIndex = -1;
    popup.focus();
    if (listed.length > 0) {
      host.send({
        type: "types",
        id,
        uri,
        offsets: listed.map((wire) => wire.start),
        captures: listed.map((wire) => wire.captures),
      });
    }
  }

  /**
   * Writes a wire's type into its cell, each type it names a link to that type,
   * which a pointer follows with Ctrl, as in the diagram, and a key without.
   */
  function fill({ cell, wire, uri }, text) {
    cell.replaceChildren(
      ...typeParts(text).map(({ text, name }) => {
        if (name === undefined) return text;
        const link = document.createElement("button");
        link.type = "button";
        link.textContent = text;
        link.addEventListener("click", (event) => {
          if (event.detail > 0 && !navigating(event)) return;
          close();
          host.send({
            type: "typeDefinition",
            uri,
            offset: wire.start,
            captures: wire.captures,
            name,
          });
        });
        return link;
      }),
    );
  }

  /** Ctrl, or Cmd on macOS, as an editor goes to a definition. */
  const navigating = (event) => event.ctrlKey || event.metaKey;
  /** The last pointer move over the diagram, for a modifier pressed in place. */
  let pointer = null;
  diagram.addEventListener("pointermove", (event) => {
    pointer = event;
    highlight(targets(event, navigating(event)));
  });
  // Ctrl or Cmd with the wheel zooms, as a touchpad's pinch does.
  diagram.addEventListener(
    "wheel",
    (event) => {
      if (!navigating(event)) return;
      event.preventDefault();
      setZoom(zoom * Math.exp(-event.deltaY * WHEEL), event);
    },
    { passive: false },
  );
  diagram.addEventListener("pointerleave", () => {
    pointer = null;
    highlight([]);
  });
  for (const name of ["keydown", "keyup"]) {
    window.addEventListener(name, (event) => {
      if (event.key === "Escape") {
        close();
      }
      popup?.classList.toggle("kaalang-linking", navigating(event));
      if (pointer !== null) {
        highlight(targets(pointer, navigating(event)));
      }
    });
  }
  diagram.addEventListener("click", (event) => {
    const navigate = navigating(event);
    const found = targets(event, navigate);
    if (found.length > 0 && navigate) {
      event.preventDefault();
      host.send(request(found[0], drawn.uris, drawn.texts, drawn.cards?.[0]));
    } else if (found.length > 0) {
      open(wires(found, drawn.wires), event);
    }
  });
  // A popup closes on a click elsewhere, even in the editor, and as its line
  // scrolls away.
  window.addEventListener("pointerdown", (event) => {
    if (popup?.contains(event.target) === false) {
      close();
    }
  });
  window.addEventListener("blur", close);
  diagram.addEventListener("scroll", close);

  // A frame keeps a mouse's back and forward buttons from the editor, which
  // goes through its history with them everywhere else. Pressed, they and a
  // navigating click leave the focus in the editor: a diagram that takes it
  // is a stop in that history where nothing moves, and drops every stop ahead.
  root.addEventListener("mousedown", (event) => {
    if (event.button === 3 || event.button === 4 || navigating(event)) {
      event.preventDefault();
    }
  });
  root.addEventListener("mouseup", (event) => {
    if (event.button === 3 || event.button === 4) {
      event.preventDefault();
      host.send({ type: event.button === 3 ? "back" : "forward" });
    }
  });

  // After `start` returns, so that the host holds the receiver by then.
  queueMicrotask(() => host.send({ type: "ready" }));

  return (message) => {
    switch (message.type) {
      case "document": {
        // A host leaves out the text the page has.
        const text = message.text ?? state.text;
        const cycles = collapsed.get(message.uri);
        if (cycles !== undefined && cycles.text !== text) {
          cycles.positions = carry(cycles.positions, cycles.text, text);
          cycles.text = text;
          if (cycles.positions.length === 0) collapsed.delete(message.uri);
          remember();
        }
        if (message.uri !== state.uri) {
          collapseAll.disabled = expandAll.disabled = true;
          type = null;
          state.cfg = "";
          state.kaalang = null;
          state.waitingForTarget = !!message.waitForTarget;
          state.uri = message.uri;
          state.declared = null;
          drawn = null;
          show(null);
          redraw(
            state.waitingForTarget
              ? '<p class="kaalang-empty" role="status">Loading diagram…</p>'
              : "",
          );
          askTarget();
        } else if (text !== state.text) {
          settle(false);
        }
        if (text !== state.text) {
          // A list's offsets count in the text it was opened on.
          close();
          type?.edited();
        }
        state.text = text;
        state.cursor = message.cursor;
        schedule(PAUSE);
        break;
      }
      case "target":
        if (message.id !== target) break;
        if (
          state.waitingForTarget ||
          message.cfg !== state.cfg ||
          (message.kaalang ?? null) !== state.kaalang
        ) {
          state.waitingForTarget = false;
          state.cfg = message.cfg;
          state.kaalang = message.kaalang ?? null;
          type = null;
          close();
          schedule(0);
        }
        break;
      case "changed":
        settle(true);
        break;
      case "referrers":
        if (type?.receive(message)) schedule(0);
        break;
      case "session":
        for (const [uri, cycles] of message.session?.collapsed ?? []) {
          collapsed.set(uri, cycles);
        }
        break;
      case "view": {
        const kept = message.view?.zoom ?? "fit";
        fit = kept === "fit";
        if (!fit) zoom = clampZoom(kept);
        resize();
        break;
      }
      case "settings":
        settings = { style: knownStyle(message.style), theme: message.theme };
        restyle();
        break;
      case "types":
        if (message.id !== listing) {
          break;
        }
        for (const [offset, type] of Object.entries(message.types)) {
          const listed = typeCells.get(Number(offset));
          if (listed !== undefined) {
            fill(listed, type ?? "");
          }
        }
        break;
    }
  };
}

/**
 * Fit the clickable source ranges to the glyphs the browser drew, in a card's
 * field types or a flow's parameter panel.
 */
function measureFieldText(svg, outlines) {
  const spots = [...outlines.keys()].filter((spot) => spot.fieldText);
  if (spots.length === 0) return true;
  if (!svg.getClientRects().length) return false;
  const lines = svg.querySelectorAll(
    ".field-type > tspan[x], .parameter-panel tspan[x]",
  );
  // A panel's text stands in a moved group: its glyphs count in the group's units.
  const units = svg.getScreenCTM().inverse();
  for (const spot of spots) {
    const [index, start, end] = spot.fieldText;
    const line = lines[index];
    if (!line || end > line.getNumberOfChars()) continue;
    const toSvg = units.multiply(line.getScreenCTM());
    let left = Infinity;
    let right = -Infinity;
    for (let at = start; at < end; ++at) {
      const glyph = line.getExtentOfChar(at);
      left = Math.min(left, glyph.x);
      right = Math.max(right, glyph.x + glyph.width);
    }
    if (left < right) {
      spot.left = new DOMPoint(left, 0).matrixTransform(toSvg).x;
      spot.right = new DOMPoint(right, 0).matrixTransform(toSvg).x;
    }
  }
  // Finish reading layout before changing any live SVG rectangle.
  for (const spot of spots) {
    const rect = outlines.get(spot);
    rect.setAttribute("x", spot.left);
    rect.setAttribute("width", spot.right - spot.left);
  }
  return true;
}
