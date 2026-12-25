// Plays the page's races against the real worker, timing its answers through a
// wrapped `Worker`.

import { WORKER_IDLE } from "../bindings.js";
import { SETTLE, start } from "../page.js";
import { isDark } from "../styles.js";

const built = new URL("/target/wasm/web/", location.href);
const wasm = {
  worker: new URL("../worker.js", import.meta.url).href,
  glue: new URL("kaalang_js.js", built).href,
  module: new URL("kaalang_js_bg.wasm", built).href,
};
const missing = new URL("missing", built).href;

const flow =
  "#[kaa]\nfn settle(first: u8) -> u8 {\n    |first| return first;\n}\n";
const inFlow = flow.indexOf("return");
const types =
  '#[kaa]\nstruct Member {\n    id: u8,\n}\n\n#[kaa]\nstruct Team {\n    #[kaa::refer(Member, "The lead.")]\n    lead: u8,\n}\n';
const member = "#[kaa] pub struct Member;";
const review =
  '#[kaa] pub struct Review { #[kaa::refer(crate::api::Author, "The reviewer.")] id: u8 }';
/** Two flows named `first` and `second`. */
const two = (first, second) =>
  `${flow.replace("settle", first)}${flow.replace("settle", second)}`;
/** Two cycles side by side. */
const steps = `#[kaa]
fn twice(limit: u8) -> u8 {
    #[kaa::action("Start at zero.")]
    let mut count = || 0;

    #[kaa::cycle("Count up.")]
    let up = loop {
        #[kaa::question("Below the limit?")]
        let (again, up) = |&count, &limit| *count < *limit;

        #[kaa::action("Step.")]
        |again, &mut count| *count += 1;

        |again| continue;
    };

    #[kaa::cycle("Count down.")]
    let down = |up| loop {
        #[kaa::question("Above zero?")]
        let (again, down) = |&count, &limit| *count > 0 && *limit > 0;

        #[kaa::action("Step.")]
        |again, &mut count| *count -= 1;

        |again| continue;
    };

    |down, count| return count;
}
`;
/** A `#rrggbb` color as `isDark` takes it. */
const hex = (color) =>
  `rgb(${color.match(/[0-9a-f]{2}/g).map((part) => parseInt(part, 16))})`;
const nested = 200_000;
const deep = flow.replace(
  "return first",
  `return ${"(".repeat(nested)}first${")".repeat(nested)}`,
);

/**
 * Each runs once with a call's name: as the page posts it, or before its
 * answer lands; `memory`, when set, stands for the size each answer reports.
 */
const hooks = { posted: null, answering: null, memory: null };
let sent = 0;
let answered = 0;
/** How many workers pages have started. */
let workers = 0;
window.Worker = class extends Worker {
  #names = new Map();

  constructor(...args) {
    super(...args);
    workers += 1;
  }

  postMessage(message, ...rest) {
    super.postMessage(message, ...rest);
    if (message.name) {
      sent += 1;
      this.#names.set(message.id, message.name);
      hooks.posted?.(message.name, message.args);
    }
  }

  set onmessage(listener) {
    super.onmessage = (event) => {
      answered += 1;
      hooks.answering?.(this.#names.get(event.data.id));
      if (hooks.memory !== null) event.data.memory = hooks.memory;
      listener(event);
    };
  }
};

/** Runs `action` the first time `name` is `when`. */
function on(when, name, action) {
  hooks[when] = (called) => {
    if (called === name) {
      hooks[when] = null;
      action();
    }
  };
}

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Waits until every call posted has its answer and the page has paused, or 5 s. */
async function settled() {
  for (let quiet = 0, waited = 0; quiet < 3 && waited < 5000; waited += 100) {
    await wait(100);
    quiet = sent > 0 && sent === answered ? quiet + 1 : 0;
  }
}

/**
 * A page of its own, with the bindings' files `wasm` overrides. It lays out
 * unseen, so that it takes clicks, and keeps the host requests under test.
 */
function open(overrides = {}) {
  const root = document.createElement("div");
  root.style.cssText =
    "position: fixed; top: 0; left: 0; opacity: 0; pointer-events: none";
  document.body.append(root);
  const requests = [];
  const targets = [];
  const sessions = [];
  const receive = start(root, {
    send: (message) => {
      if (message.type === "target") targets.push(message);
      // A copy, as a host serializes it.
      if (message.type === "session")
        sessions.push(structuredClone(message.session));
      if (
        ["types", "referrers", "reveal", "definition"].includes(message.type)
      ) {
        requests.push(message);
      }
    },
    wasm: { ...wasm, ...overrides },
  });
  const banner = root.querySelector(".kaalang-banner");
  return {
    receive,
    visible: (shown) => {
      root.style.display = shown ? "" : "none";
    },
    /** A Ctrl+click on `name` in the line `field` of `lines`, from the end when negative. */
    clickType(field, name, lines = ".field-type") {
      const line = [...root.querySelectorAll(lines)].at(field);
      const box = line.getExtentOfChar(line.textContent.lastIndexOf(name));
      const at = new DOMPoint(
        box.x + box.width / 2,
        box.y + box.height / 2,
      ).matrixTransform(line.getScreenCTM());
      line.dispatchEvent(
        new MouseEvent("click", {
          bubbles: true,
          ctrlKey: true,
          clientX: at.x,
          clientY: at.y,
        }),
      );
    },
    show: (text, cursor, uri = "a") =>
      receive({ type: "document", uri, text, cursor }),
    /** Answers the latest question for the cfg set of `uri`, or of any document. */
    target(cfg, uri) {
      const asked = targets.findLast(
        (question) => (uri ?? question.uri) === question.uri,
      );
      receive({ type: "target", id: asked.id, cfg });
    },
    banner: () => (banner.hidden ? null : banner.textContent),
    cards: () => root.querySelectorAll(".kaalang-diagram .card-outline").length,
    fieldNames: () =>
      [...root.querySelectorAll(".field-name > text:not(.md-badge)")].map(
        (node) => node.textContent.trim(),
      ),
    /** A navigating click on the middle of a card hotspot. */
    clickCard(kind, index = 0) {
      const spot = root.querySelectorAll(
        `.kaalang-hotspots rect[data-kind="${kind}"]`,
      )[index];
      const rect = spot.getBoundingClientRect();
      spot.dispatchEvent(
        new MouseEvent("click", {
          bubbles: true,
          ctrlKey: true,
          clientX: rect.x + rect.width / 2,
          clientY: rect.y + rect.height / 2,
        }),
      );
    },
    /** Answers `request` with the references at `offsets` of `text`. */
    refer: (request, text, offsets) =>
      receive({
        type: "referrers",
        id: request.id,
        files: [{ uri: "a", text, cfg: "", offsets }],
      }),
    drawn: () => root.querySelector(".kaalang-diagram svg") !== null,
    diagram: root.querySelector(".kaalang-diagram"),
    root,
    loading: () => !!root.querySelector('.kaalang-diagram [role="status"]'),
    /** The name of the flow drawn. */
    flow: () =>
      root
        .querySelector(".kaalang-diagram svg title")
        ?.textContent.split(" ")
        .at(-1),
    /** Clicks the middle of the first vertical connection. */
    click() {
      const strip = [...root.querySelectorAll(".kaalang-hotspots > rect")].find(
        (rect) =>
          rect.dataset.kind === "connection" &&
          rect.getAttribute("width") === "24",
      );
      const { x, y, width, height } = strip.getBoundingClientRect();
      const [clientX, clientY] = [x + width / 2, y + height / 2];
      strip.dispatchEvent(
        new MouseEvent("click", { bubbles: true, clientX, clientY }),
      );
    },
    requests,
    /** The questions for the cfg set, in the order asked. */
    targets,
    /** The sessions the page sent, in order. */
    sessions,
    /** Answers `request` with `type` for each offset. */
    answer: (request, type) =>
      receive({
        type: "types",
        id: request.id,
        types: Object.fromEntries(request.offsets.map((at) => [at, type])),
      }),
    /** The types the open list shows, or `null` when none is open. */
    types: () =>
      root.querySelector(".kaalang-popup")?.querySelector("span").textContent ??
      null,
    collapse: () => root.querySelector(".kaalang-collapse-all").click(),
    expand: () => root.querySelector(".kaalang-expand-all").click(),
    /** Clicks the button of the cycle at `index` among those `expanded` or not. */
    toggle: (expanded, index = 0) =>
      root
        .querySelectorAll(
          `.kaalang-toggles button[aria-expanded="${expanded}"]`,
        )
        [index].click(),
    /** The descriptions of the cycles drawn as one node. */
    collapsed: () =>
      [...root.querySelectorAll(".kaalang-diagram svg .cycle > title")].map(
        (title) => title.textContent,
      ),
  };
}

const checks = {
  async "an answer about the last document is not drawn on the next"() {
    const page = open();
    let late;
    on("posted", "drawFlow", () => page.show("fn plain() {}\n", 0, "b"));
    // What shows once the last document's diagram has arrived.
    on("answering", "drawFlow", () => setTimeout(() => (late = page.drawn())));
    page.show(flow, inFlow);
    await settled();
    return late === false && !page.drawn();
  },
  async "an edit overtakes a drawing before the typing pause ends"() {
    const page = open();
    let stale;
    on("answering", "drawFlow", () => {
      page.show(flow.replace("settle", "updated"), inFlow);
      setTimeout(() => (stale = page.drawn()));
    });
    page.show(flow, inFlow);
    await settled();
    return stale === false && page.flow() === "updated";
  },
  async "a new document starts with its own cfg"() {
    const page = open();
    const source = `#[cfg(enabled)]\n${two("enabled", "fallback")}`;
    page.show(source, 0);
    page.target("enabled");
    await settled();
    const first = page.flow();
    page.show(source, 0, "b");
    await settled();
    return first === "enabled" && page.flow() === "fallback";
  },
  async "a flow found in the last document is not drawn from the next"() {
    const page = open();
    const last = two("alpha", "beta");
    on("answering", "declaredRanges", () =>
      page.show(`// b\n${two("gamma", "delta")}`, 0, "b"),
    );
    // The cursor in the last document's second flow; the next draws its first.
    page.show(last, last.lastIndexOf("return"));
    await settled();
    return page.flow() === "gamma";
  },
  async "cursor moves reuse one declaration index per source and cfg"() {
    const page = open();
    let indexes = 0;
    // A drawing reads the declarations when it asks for them last.
    hooks.posted = (name, args) => {
      if (name === "declaredRanges" || args.at(-1) === true) ++indexes;
    };
    const source = two("alpha", "beta");
    page.show(source, source.indexOf("alpha"));
    await settled();
    page.show(source, source.indexOf("beta"));
    await settled();
    if (indexes !== 1 || page.flow() !== "beta") return false;
    page.target("enabled");
    await settled();
    page.show("// 🦀\n" + source, 0);
    await settled();
    return indexes === 3 && page.flow() === "beta";
  },
  async "a flow an edit breaks lets the cursor reach another flow"() {
    const page = open();
    const source = two("alpha", "beta");
    page.show(source, source.indexOf("alpha"));
    await settled();
    const broken = source.replace(
      "|first| return first;",
      "|missing| return missing;",
    );
    page.show(broken, broken.indexOf("alpha"));
    await settled();
    const banner = page.banner();
    page.show(broken, broken.indexOf("beta"));
    await settled();
    return banner !== null && page.banner() === null && page.flow() === "beta";
  },
  async "an edit reads its text once and draws what the cursor is in"() {
    const page = open();
    const source = two("alpha", "beta");
    page.show(source, source.indexOf("alpha"));
    await settled();
    const reads = [];
    hooks.posted = (name) => reads.push(name);
    const edited = `// An edit.\n${source}`;
    page.show(edited, edited.indexOf("alpha"));
    await settled();
    const once = String(reads) === "drawFlow" && page.flow() === "alpha";
    const moved = `${edited}\n`;
    page.show(moved, moved.indexOf("beta"));
    await settled();
    return once && page.flow() === "beta";
  },
  async "a click on a visible generic argument uses the browser's glyph geometry"() {
    const page = open();
    const source =
      "struct Profile<T> { a: std::collections::HashMap<AccountId, T>, b: std::collections::HashMap<𐐀ccount, T> }";
    page.visible(false);
    page.show(source, source.indexOf("Profile"));
    await settled();
    page.visible(true);
    for (const [field, name, offset] of [
      [0, "T", source.indexOf(", T>") + 2],
      [1, "𐐀", source.indexOf("𐐀")],
      [1, "T", source.lastIndexOf(", T>") + 2],
    ]) {
      page.clickType(field, name);
      const jump = page.requests.at(-1);
      if (jump.type !== "definition" || jump.offset !== offset) return false;
    }
    return true;
  },
  async "a click on a parameter's type in the panel uses the browser's glyph geometry"() {
    // Spaced letters stand far from the renderer's estimate in any font.
    const spaced = document.createElement("style");
    spaced.textContent = ".parameter-panel text { letter-spacing: 4px; }";
    document.head.append(spaced);
    try {
      const page = open();
      const source = flow.replace(
        "first: u8",
        "first: u8, _held: std::vec::Vec<X>",
      );
      page.visible(false);
      page.show(source, source.indexOf("return"));
      await settled();
      page.visible(true);
      page.clickType(-1, "X", ".parameter-panel tspan");
      const jump = page.requests.at(-1);
      return (
        jump?.type === "definition" && jump.offset === source.indexOf("X>")
      );
    } finally {
      spaced.remove();
    }
  },
  async "a document without its text moves the cursor in the text the page has"() {
    const page = open();
    const source = two("alpha", "beta");
    page.show(source, source.indexOf("alpha"));
    await settled();
    page.receive({
      type: "document",
      uri: "a",
      cursor: source.indexOf("beta"),
    });
    await settled();
    return page.flow() === "beta";
  },
  async "the last flow follows its path when another flow moves into its position"() {
    const page = open();
    const both = two("alpha", "beta") + flow.replace("settle", "gamma");
    page.show(both, both.indexOf("fn beta"));
    await settled();
    page.show(`// outside\n${flow}${both}`, 0);
    await settled();
    const kept = page.flow();
    page.show(`// outside\n${two("alpha", "gamma")}`, 0);
    await settled();
    return kept === "beta" && page.flow() === "alpha";
  },
  async "the banner goes once the text parses, the cursor outside every flow"() {
    const page = open();
    page.show("fn (\n", 0);
    await settled();
    const shown = page.banner() !== null;
    page.show("fn f() {}\n", 0);
    await settled();
    return shown && page.banner() === null;
  },
  async "bindings that do not load are an internal error"() {
    const page = open({ glue: missing });
    page.show(flow, inFlow);
    await settled();
    return page.banner()?.startsWith("Internal error") ?? false;
  },
  async "a module that does not load is an internal error"() {
    const page = open({ module: missing });
    page.show(flow, inFlow);
    await settled();
    return page.banner()?.startsWith("Internal error") ?? false;
  },
  async "a type asked for an earlier list does not fill a later one"() {
    const page = open();
    page.show(flow, inFlow);
    await settled();
    page.click();
    page.click();
    const [early, late] = page.requests;
    page.answer(early, "u16");
    const kept = page.types();
    page.answer(late, "u8");
    return kept === "" && page.types() === "u8";
  },
  async "a list opened while the diagram updates closes with it"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    on("posted", "drawFlow", () => page.click());
    page.collapse();
    await settled();
    return page.requests.length === 1 && page.types() === null;
  },
  async "a cycle's button collapses that cycle alone, and again expands it"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.toggle(true, 1);
    await settled();
    const alone = page.collapsed();
    page.toggle(false);
    await settled();
    return String(alone) === "Count down." && page.collapsed().length === 0;
  },
  async "collapse all before anything is drawn does nothing"() {
    const page = open();
    page.collapse();
    page.show(steps, 0);
    await settled();
    return page.drawn() && page.collapsed().length === 0;
  },
  async "a cycle's button lists no wires"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.toggle(true);
    await settled();
    return page.types() === null && page.collapsed().length === 1;
  },
  async "collapse all and expand all reach every cycle"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.collapse();
    await settled();
    const all = page.collapsed().length;
    page.expand();
    await settled();
    return all === 2 && page.collapsed().length === 0;
  },
  async "a collapsed cycle stays so through edits and a visit elsewhere"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.toggle(true, 1);
    await settled();
    // A new cycle before both, its output consumed, then an edit inside the
    // first cycle.
    const top = steps.indexOf("    #[kaa::action");
    const added = `${steps.slice(0, top)}    #[kaa::cycle("Added.")]\n    let ready = loop {\n        #[kaa::question("Ready?")]\n        let (ready, again) = |&limit| *limit > 0;\n\n        |again| continue;\n    };\n\n${steps.slice(top)}`;
    const consumed = added.replace("count = || 0", "count = |ready| 0");
    const edited = consumed.replace("Count up.", "Count up now.");
    page.show(added, 0);
    page.show(consumed, 0);
    page.show(edited, 0);
    page.show(flow, inFlow, "b");
    await settled();
    page.show(edited, 0);
    await settled();
    return String(page.collapsed()) === "Count down.";
  },
  async "a page started again keeps its collapsed cycles through an edit meanwhile"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.toggle(true, 1);
    await settled();
    const again = open();
    again.receive({ type: "session", session: page.sessions.at(-1) });
    // The edit moves the collapsed cycle's start.
    again.show(steps.replace("Count up.", "Count up now."), 0);
    await settled();
    return String(again.collapsed()) === "Count down.";
  },
  async "an edit sends the collapsed cycles carried into the new text"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    page.toggle(true, 1);
    await settled();
    const [[, before]] = page.sessions.at(-1).collapsed;
    // Four characters before the collapsed cycle.
    const edited = steps.replace("Count up.", "Count up now.");
    page.show(edited, 0);
    await settled();
    const [[, after]] = page.sessions.at(-1).collapsed;
    return (
      after.text === edited &&
      String(after.positions) === String(before.positions.map((at) => at + 4))
    );
  },
  async "a type draws the types the host finds referring to it"() {
    const page = open();
    page.show(types, types.indexOf("Member {"));
    await settled();
    const alone = page.cards();
    const [asked] = page.requests;
    page.refer(asked, types, [types.indexOf("Member, ")]);
    await settled();
    return asked?.type === "referrers" && alone === 1 && page.cards() === 2;
  },
  async "a file without flows shows its first type before the cursor enters one"() {
    const page = open();
    page.show(`// Types only.\n${types}`, 0);
    await settled();
    // The diagram's title ends with the name of what it draws.
    return page.cards() === 1 && page.flow() === "Member";
  },
  async "a card from another file draws and navigates from its own file"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const [refs] = page.requests;
    page.receive({
      type: "referrers",
      id: refs.id,
      files: [
        {
          uri: "review.rs",
          text: review,
          cfg: "",
          offsets: [review.indexOf("Author")],
        },
      ],
    });
    await settled();
    if (page.cards() !== 2) return false;
    page.clickCard("header");
    const jump = page.requests.at(-1);
    page.clickCard("target");
    const target = page.requests.at(-1);
    return (
      jump?.type === "reveal" &&
      jump.uri === "review.rs" &&
      jump.text === review &&
      jump.start === review.indexOf("Review") &&
      target.type === "reveal" &&
      target.uri === "a" &&
      target.text === member &&
      target.start === member.indexOf("Member") &&
      target.end === target.start + "Member".length &&
      target.origin?.uri === "review.rs" &&
      target.origin.text === review
    );
  },

  async "the same relationship token opens the focus it was drawn for"() {
    const page = open();
    const text =
      '#[kaa] pub struct Report { #[kaa::refer(crate::Focus, "Owner")] id: u8, #[kaa::refer(crate::Other, "Other")] other: u8 }';
    for (const uri of ["a.rs", "b.rs"]) {
      const root = `// 🦀 ${uri}\npub struct Focus; pub struct Other; mod shared;`;
      const start = root.indexOf("Focus");
      page.show(root, start, uri);
      await settled();
      const refs = page.requests.findLast((r) => r.type === "referrers");
      page.receive({
        ...refs,
        files: [
          { uri: "shared.rs", text, cfg: "", offsets: [text.indexOf("Focus")] },
        ],
      });
      await settled();
      if (page.cards() !== 2) return false;
      page.clickCard("target");
      const jump = page.requests.at(-1);
      if (
        jump.type !== "reveal" ||
        jump.uri !== uri ||
        jump.text !== root ||
        jump.start !== start ||
        jump.end !== start + "Focus".length ||
        jump.origin?.uri !== "shared.rs" ||
        jump.origin.text !== text
      )
        return false;
      page.clickCard("target", 1);
      const other = page.requests.at(-1);
      if (
        other.type !== "definition" ||
        other.uri !== "shared.rs" ||
        other.text !== text ||
        other.offset !== text.indexOf("Other")
      )
        return false;
    }
    return true;
  },
  async "a refreshed type ignores references from its older workspace snapshot"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const old = page.requests.at(-1);
    page.receive({ type: "changed" });
    // The page asks again once changes pause.
    await wait(SETTLE + 100);
    const newer = page.requests.at(-1);
    const files = (offsets) => [
      { uri: "review.rs", text: review, cfg: "", offsets },
    ];
    page.receive({ type: "referrers", id: newer.id, files: files([]) });
    page.receive({
      type: "referrers",
      id: old.id,
      files: files([review.indexOf("Author")]),
    });
    await settled();
    return old.id !== newer.id && page.cards() === 1;
  },

  async "references from a previous text or cfg cannot add a card"() {
    const page = open();
    const cursor = types.indexOf("Member {");
    const offset = types.indexOf("Member, ");
    page.show(types, cursor);
    await settled();
    const [first] = page.requests;
    page.refer(first, types, [offset]);
    await settled();
    const edited = types.replace("refer(Member", "refer(OtherX");
    page.show(edited, cursor);
    await settled();
    const second = page.requests.at(-1);
    page.target("test");
    await settled();
    page.refer(second, edited, [offset]);
    await settled();
    return (
      first !== second && second !== page.requests.at(-1) && page.cards() === 1
    );
  },
  async "a type draws in the cfg of its document's target"() {
    const page = open();
    const text =
      "pub struct Focus { #[cfg(red)] red_field: u8, #[cfg(blue)] blue_field: u8 }";
    page.receive({
      type: "document",
      uri: "a",
      text,
      cursor: 0,
      waitForTarget: true,
    });
    await settled();
    if (page.drawn() || page.requests.length) return false;
    page.target("red", "a");
    await settled();
    if (!page.fieldNames().includes("red_field")) return false;
    page.target("blue", "a");
    await settled();
    return (
      page.fieldNames().includes("blue_field") &&
      !page.fieldNames().includes("red_field")
    );
  },

  async "a pending Cargo target leaves flows available and only its document's reply shows a type"() {
    const page = open();
    const pending = (uri, text, cursor) =>
      page.receive({
        type: "document",
        uri,
        text,
        cursor,
        waitForTarget: true,
      });
    pending("flow.rs", flow, inFlow);
    await settled();
    if (page.flow() !== "settle" || page.loading()) return false;
    pending("model.rs", member, member.indexOf("Member"));
    page.target("", "flow.rs");
    await settled();
    if (
      !page.loading() ||
      page.drawn() ||
      page.requests.some((r) => r.type === "referrers")
    )
      return false;
    // A file without a Cargo owner can draw as soon as the empty target arrives.
    page.target("", "model.rs");
    await settled();
    return page.cards() === 1 && !page.loading();
  },
  async "a finished type stays visible until refreshed references arrive"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const reply = (offsets) =>
      page.receive({
        type: "referrers",
        id: page.requests.findLast((r) => r.type === "referrers").id,
        files: [{ uri: "review.rs", text: review, cfg: "", offsets }],
      });
    reply([review.indexOf("Author")]);
    await settled();
    if (page.cards() !== 2) return false;
    page.receive({ type: "changed" });
    await wait(SETTLE + 100);
    await settled();
    if (page.cards() !== 2) return false;
    reply([]);
    await settled();
    return page.cards() === 1;
  },

  async "a new style reaches a type whose references are being refreshed"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    page.receive({
      type: "referrers",
      id: page.requests.findLast((r) => r.type === "referrers").id,
      files: [
        {
          uri: "review.rs",
          text: review,
          cfg: "",
          offsets: [review.indexOf("Author")],
        },
      ],
    });
    await settled();
    page.receive({ type: "changed" });
    await wait(SETTLE + 100);
    page.receive({ type: "settings", style: "blueprint", theme: "auto" });
    await settled();
    return (
      page.cards() === 2 && page.diagram.innerHTML.includes("kaalang-grid")
    );
  },

  async "a page without a document stays empty in every style"() {
    const page = open();
    await settled();
    page.receive({ type: "settings", style: "blueprint", theme: "auto" });
    await settled();
    return page.diagram.innerHTML === "";
  },

  async "an edit of the focus keeps another file's cards until its new answer"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const [asked] = page.requests;
    page.receive({
      type: "referrers",
      id: asked.id,
      files: [
        {
          uri: "review.rs",
          text: review,
          cfg: "",
          offsets: [review.indexOf("Author")],
        },
      ],
    });
    await settled();
    if (page.cards() !== 2) return false;
    const added = "// An edit above the type.\n";
    page.show(added + member, added.length + member.indexOf("Member"));
    await settled();
    const again = page.requests.findLast((r) => r.type === "referrers");
    return (
      again.id !== asked.id &&
      again.offset === asked.offset + added.length &&
      page.cards() === 2
    );
  },

  async "an edit undone before its drawing asks the host again"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const [asked] = page.requests;
    // A host drops the search an edit overtakes; the undo leaves nothing to draw.
    page.show(`${member}\n`, member.indexOf("Member"));
    page.show(member, member.indexOf("Member"));
    await settled();
    const again = page.requests.findLast((r) => r.type === "referrers");
    return again.id !== asked.id && again.offset === asked.offset;
  },

  async "a search names the text its offset counts in"() {
    const page = open();
    page.show(member, member.indexOf("Member"));
    await settled();
    const added = "// An edit above the type.\n";
    page.show(added + member, 0);
    await settled();
    const [first, second] = page.requests;
    return first.text === member && second.text === added + member;
  },

  async "a change before an edit's drawing asks nothing for the last text"() {
    const page = open();
    const cursor = types.indexOf("Member {");
    page.show(types, cursor);
    await settled();
    page.refer(page.requests[0], types, [types.indexOf("Member, ")]);
    await settled();
    // A text that does not parse draws nothing until the next edit.
    page.show(types.replace("id: u8,", "id: u8,,"), cursor);
    page.receive({ type: "changed" });
    await wait(SETTLE + 100);
    await settled();
    const fixed = types.replace("id: u8,", "id: u8,\n    rank: u8,");
    page.show(fixed, cursor);
    await settled();
    const asked = page.requests.filter((r) => r.type === "referrers");
    return (
      asked.length === 2 &&
      asked[1].text === fixed &&
      page.fieldNames().includes("rank")
    );
  },

  async "an edit asks for the cfg set again once changes pause"() {
    const page = open();
    page.show(flow, inFlow);
    await settled();
    const asked = page.targets.length;
    page.show(`${flow}\n`, inFlow);
    await wait(SETTLE + 100);
    return page.targets.length === asked + 1;
  },

  async "a change the host reports asks for the cfg set again once changes pause"() {
    const page = open();
    page.show(flow, inFlow);
    await settled();
    const asked = page.targets.length;
    page.receive({ type: "changed" });
    await wait(SETTLE + 100);
    return page.targets.length === asked + 1;
  },

  async "a change before any document asks for no cfg set"() {
    const page = open();
    page.receive({ type: "changed" });
    await wait(SETTLE + 100);
    return page.targets.length === 0;
  },

  async "a zoom out at the diagram's end keeps the point under the pointer"() {
    const page = open();
    page.show(steps, 0);
    await settled();
    const { diagram } = page;
    // A view smaller than the diagram, at 100%, scrolled to its end.
    diagram.style.cssText = "flex: none; width: 300px; height: 300px";
    page.receive({ type: "view", view: { zoom: 1 } });
    diagram.scrollTop = diagram.scrollHeight;
    const end = diagram.scrollTop;
    const svg = diagram.querySelector("svg");
    const box = diagram.getBoundingClientRect();
    const [clientX, clientY] = [
      box.left + 150,
      box.top + diagram.clientHeight - 1,
    ];
    const under = () =>
      new DOMPoint(clientX, clientY).matrixTransform(
        svg.getScreenCTM().inverse(),
      ).y;
    const before = under();
    diagram.dispatchEvent(
      new WheelEvent("wheel", {
        deltaY: 100,
        ctrlKey: true,
        clientX,
        clientY,
        cancelable: true,
      }),
    );
    return end > 0 && Math.abs(under() - before) < 1;
  },

  async "a style set before the document draws, and a new one replaces it"() {
    const page = open();
    page.receive({ type: "settings", style: "rails", theme: "auto" });
    page.show(flow, inFlow);
    await settled();
    const first = page.diagram.innerHTML;
    page.receive({ type: "settings", style: "blueprint", theme: "auto" });
    await settled();
    return (
      first.includes('class="connection main-route"') &&
      page.diagram.innerHTML.includes("kaalang-grid")
    );
  },

  async "a change of theme redraws in the style's colors for it"() {
    const page = open();
    page.show(flow, inFlow);
    await settled();
    const ground = () =>
      page.diagram.querySelector("rect").getAttribute("fill");
    const light = ground();
    page.root.style.setProperty("--vscode-editor-background", "#1e1e1e");
    await settled();
    const dark = ground();
    page.visible(false);
    await settled();
    page.root.style = "";
    page.visible(true);
    await settled();
    return isDark(hex(dark)) && !isDark(hex(light)) && ground() === light;
  },

  async "a new style keeps the keyboard on the cycle's button and the view where it was"() {
    const page = open();
    page.root.style.height = "150px";
    page.show(steps, 0);
    await settled();
    const button = () => page.diagram.querySelector(".kaalang-toggles button");
    const before = button();
    before.focus();
    page.diagram.scrollTop = page.diagram.scrollHeight;
    const end = page.diagram.scrollTop;
    // The checks may run in a tab without the focus.
    document.hasFocus = () => true;
    page.receive({ type: "settings", style: "rails", theme: "auto" });
    await settled();
    delete document.hasFocus;
    return (
      end > 0 &&
      page.diagram.scrollTop === end &&
      before !== button() &&
      document.activeElement === button()
    );
  },

  async "a theme set in the settings holds under every theme of the editor"() {
    const page = open();
    page.receive({ type: "settings", style: "cards", theme: "dark" });
    page.show(flow, inFlow);
    await settled();
    const ground = () =>
      isDark(hex(page.diagram.querySelector("rect").getAttribute("fill")));
    const dark = ground();
    page.root.style.setProperty("--vscode-editor-background", "#1e1e1e");
    page.receive({ type: "settings", style: "cards", theme: "light" });
    await settled();
    const light = !ground();
    page.receive({ type: "settings", style: "cards", theme: "auto" });
    await settled();
    return dark && light && ground();
  },

  async "an outline stands out from a diagram in another theme than the editor's"() {
    const page = open();
    page.show(flow, inFlow);
    const outlineIsDark = async (editor, theme) => {
      page.root.style.setProperty("--vscode-editor-background", editor);
      page.receive({ type: "settings", style: "cards", theme });
      await settled();
      const outline = page.diagram.querySelector(".kaalang-hotspots > rect");
      return isDark(getComputedStyle(outline).stroke);
    };
    return (
      !(await outlineIsDark("#ffffff", "dark")) &&
      (await outlineIsDark("#1e1e1e", "light"))
    );
  },

  async "a worker grown past the memory limit gives way to a new one after a pause"() {
    const page = open();
    const before = workers;
    hooks.memory = Infinity;
    page.show(flow, inFlow);
    await settled();
    page.show(flow.replace("settle", "busy"), inFlow);
    await settled();
    // A worker in use keeps its memory.
    const busy = workers - before;
    hooks.memory = null;
    await wait(WORKER_IDLE + 500);
    page.show(flow.replace("settle", "again"), inFlow);
    await settled();
    return busy === 1 && workers - before === 2 && page.flow() === "again";
  },

  async "after a trap, the next text draws"() {
    const page = open();
    page.show(deep, inFlow);
    await settled();
    const trapped = page.banner()?.startsWith("Internal error") ?? false;
    page.show(flow, inFlow);
    await settled();
    return trapped && page.banner() === null && page.drawn();
  },
};

const results = document.querySelector("#results");
let failed = 0;
for (const [name, check] of Object.entries(checks)) {
  hooks.posted = hooks.answering = hooks.memory = null;
  sent = answered = 0;
  let passed = false;
  try {
    passed = await check();
  } catch (error) {
    console.error(error);
  }
  failed += passed ? 0 : 1;
  const item = document.createElement("li");
  item.textContent = `${passed ? "pass" : "FAIL"}: ${name}`;
  results.append(item);
}
document.querySelector("#summary").textContent = `${failed} failed`;
