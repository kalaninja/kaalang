// Shows the shared page in a webview, in place of a Rust editor or beside it,
// and does for the page what it cannot: hands it the text and the cursor of the
// workspace's Rust document it follows, with the cfg set rust-analyzer sees it
// under, carries out a click with the editor's own actions, reads a wire's type
// from the editor's hover, and finds the references to a type.

import * as path from "node:path";
import * as vscode from "vscode";

import { RUST_ANALYZER } from "./analyzer";
import { knownModule, watchModuleSources } from "./card-places";
import { hoverType } from "./hover";
import { declaredRanges, stopModuleWorker } from "./module-sources";
import { navigate, type Navigation } from "./navigation";
import { forgetReferences, referringFiles } from "./references";
import {
  affectsCfg,
  analyzedCfg,
  analyzedKaalang,
  forgetAnalyzedCfg,
  forgetCfg,
  forgetTargets,
  inBuildDirectory,
  located,
  watchOutsideManifests,
} from "./target";

/** The panel's type, which the `when` clauses in package.json name. */
const VIEW_TYPE = "kaalang.diagram";
/** The view the page last sent, in the global state: one for every workspace. */
const VIEW = "view";
/** The section of the settings that says how diagrams are drawn. */
const SETTINGS = "kaalang.diagram";

/** What the page asks of the host; `page.js` documents each message. */
type Request =
  | { type: "ready" }
  | Navigation
  | { type: "target"; id: number; uri: string }
  | { type: "types"; id: number; uri: string; offsets: number[] }
  | {
      type: "referrers";
      id: number;
      uri: string;
      offset: number;
      text: string;
    }
  | { type: "back" | "forward" }
  | { type: "view"; view: unknown }
  | { type: "session"; session: unknown };

export function activate(context: vscode.ExtensionContext): void {
  const out = vscode.Uri.joinPath(context.extensionUri, "out");
  let panel: vscode.WebviewPanel | undefined;
  /**
   * The session the panel's page last sent, kept while the panel is open: VS
   * Code starts the page again on a move into another window.
   */
  let session: unknown;
  /**
   * The last Rust editor active, which the diagram follows while another has
   * focus. Its column stays current as groups close; hidden, it keeps its
   * document, cursor, and column.
   */
  let source: vscode.TextEditor | undefined;
  /** A newer click or a switch to another source overtakes a pending go-to. */
  let navigation = 0;
  let following = 0;
  const edited = new WeakSet<vscode.TextDocument>();
  /** Whether the page missed a `changed` while its panel was hidden. */
  let missed = false;
  /**
   * How many pages have started: VS Code starts the page again inside the same
   * panel when it moves it into another window.
   */
  let pages = 0;
  /** The document and version whose text the page has. */
  let sent: { document: vscode.TextDocument; version: number } | undefined;
  const log = vscode.window.createOutputChannel("kaalang");

  /** Follow Rust sources in an open folder or declared by one of its Cargo targets. */
  function follow(editor: vscode.TextEditor | undefined): void {
    if (
      editor &&
      editor.document.uri.toString() !== source?.document.uri.toString()
    )
      ++navigation;
    if (editor?.document.languageId !== "rust") return;
    const question = ++following;
    if (
      editor.document !== source?.document &&
      vscode.workspace.workspaceFolders?.length &&
      !vscode.workspace.getWorkspaceFolder(editor.document.uri)
    ) {
      if (panel && vscode.workspace.isTrusted)
        void located(editor.document.uri, (line) => log.appendLine(line)).then(
          ({ place }) => {
            if (place && question === following) followSource(editor);
          },
          (error) =>
            log.appendLine(`Could not read the source target: ${error}`),
        );
      return;
    }
    followSource(editor);
  }

  function followSource(editor: vscode.TextEditor): void {
    source = editor;
    send();
  }

  function settings(): object {
    const section = vscode.workspace.getConfiguration(SETTINGS);
    return {
      type: "settings",
      style: section.get("style"),
      theme: section.get("theme"),
    };
  }

  /** Hands the page the document, as on every change. */
  function send(): void {
    if (panel === undefined || source === undefined) {
      return;
    }
    const { document } = source;
    panel.title = `Diagram ${path.posix.basename(document.uri.path)}`;
    // A hidden page would draw and search for nobody: it gets the document once shown.
    if (!panel.visible) return;
    // A cursor move sends only the cursor.
    const known =
      sent?.document === document && sent.version === document.version;
    sent = { document, version: document.version };
    void panel.webview.postMessage({
      type: "document",
      uri: document.uri.toString(),
      ...(!known && { text: document.getText() }),
      waitForTarget:
        vscode.workspace.isTrusted &&
        document.uri.scheme === "file" &&
        !!vscode.workspace.workspaceFolders?.length,
      // By line and character, as the editor keeps it while text before it changes.
      cursor: document.offsetAt(source.selection.active),
    });
  }

  async function receive(request: Request): Promise<void> {
    if (request.type === "ready") ++pages;
    // An answer goes to the page that asked, not to one started since, which
    // numbers its requests anew.
    const asker = panel;
    const page = pages;
    const reply = (message: object): void => {
      if (panel === asker && pages === page) {
        void asker?.webview.postMessage(message);
      }
    };
    switch (request.type) {
      case "ready":
        // A page started anew has no text.
        sent = undefined;
        // Before the document, so that the first diagram shows in that view.
        reply(settings());
        reply({ type: "view", view: context.globalState.get(VIEW) });
        reply({ type: "session", session });
        send();
        break;
      case "view":
        void context.globalState.update(VIEW, request.view);
        break;
      case "session":
        session = request.session;
        break;
      case "target": {
        // The page asks once changes pause: rust-analyzer's sets may have moved.
        forgetAnalyzedCfg();
        const uri = vscode.Uri.parse(request.uri);
        const write = (line: string) => log.appendLine(line);
        const [cfg, kaalang] =
          uri.scheme === "file"
            ? await Promise.all([
                analyzedCfg(uri.fsPath, write),
                analyzedKaalang(uri, write),
              ])
            : ["", undefined];
        reply({ type: "target", id: request.id, cfg, kaalang });
        break;
      }
      case "definition":
      case "typeDefinition":
      case "reveal": {
        if (source !== undefined) {
          if (request.type !== "reveal") {
            void offerRustAnalyzer();
          }
          const id = ++navigation;
          await navigate(source, request, () => navigation === id);
        }
        break;
      }
      case "types":
        void offerRustAnalyzer();
        for (const offset of request.offsets) {
          void hoverAt(request.uri, offset).then((text) =>
            reply({
              type: "types",
              id: request.id,
              types: { [offset]: hoverType(text) },
            }),
          );
        }
        break;
      case "referrers": {
        // A failed search stays unanswered: the page keeps the cards it has.
        const result = await referringFiles(
          request.uri,
          request.offset,
          request.text,
          (line) => log.appendLine(line),
        ).catch((error: unknown) => {
          log.appendLine(`Could not find the referring types: ${error}`);
          return undefined;
        });
        if (result !== undefined) {
          reply({ type: "referrers", id: request.id, ...result });
        }
        break;
      }
      case "back":
        ++navigation;
        await vscode.commands.executeCommand("workbench.action.navigateBack");
        break;
      case "forward":
        ++navigation;
        await vscode.commands.executeCommand(
          "workbench.action.navigateForward",
        );
        break;
    }
  }

  function show(column: vscode.ViewColumn): void {
    // Beside the code, the focus stays there, as in every supported IDE.
    const preserveFocus = column === vscode.ViewColumn.Beside;
    if (panel !== undefined) {
      panel.reveal(column, preserveFocus);
      return;
    }
    const editor = vscode.window.activeTextEditor;
    panel = vscode.window.createWebviewPanel(
      VIEW_TYPE,
      "Diagram",
      { viewColumn: column, preserveFocus },
      {
        enableScripts: true,
        // Else every return to the diagram's tab compiles the module again.
        retainContextWhenHidden: true,
        localResourceRoots: [out],
      },
    );
    panel.iconPath = {
      light: vscode.Uri.joinPath(out, "icon-light.svg"),
      dark: vscode.Uri.joinPath(out, "icon-dark.svg"),
    };
    panel.webview.html = html(panel.webview, out);
    if (editor && editor !== source) follow(editor);
    panel.webview.onDidReceiveMessage(receive);
    panel.onDidChangeViewState(({ webviewPanel }) => {
      if (!webviewPanel.visible) return;
      if (missed) void webviewPanel.webview.postMessage({ type: "changed" });
      missed = false;
      send();
    });
    panel.onDidDispose(() => {
      missed = false;
      sent = undefined;
      ++following;
      ++navigation;
      panel = undefined;
      session = undefined;
      // Without a panel nothing reads the trees: the next one walks again.
      stopModuleWorker();
      forgetReferences();
    });
  }

  /** The manifests that list the targets, and the lockfiles with the kaalang version. */
  const manifests = vscode.workspace.createFileSystemWatcher(
    "**/Cargo.{toml,lock}",
  );
  /** Reads the targets and the set again. */
  function reconfigure(): void {
    forgetCfg();
    forgetReferences();
    changed();
  }

  let rereading: ReturnType<typeof setTimeout> | undefined;
  /** Reconfigures once manifest changes pause: cargo unpacking crates makes hundreds. */
  function reread(): void {
    clearTimeout(rereading);
    rereading = setTimeout(reconfigure, 500);
  }

  const lensesChanged = new vscode.EventEmitter<void>();
  /**
   * Tells the page and the lenses that the engine may answer otherwise:
   * rust-analyzer changes the set as it loads the workspace and reruns build
   * scripts, and publishes diagnostics as it analyzes. The page asks again once
   * changes pause, and sees an edit of the text it follows by itself.
   */
  function changed(): void {
    // The page forgets the set before it asks; the lenses have only this signal.
    forgetAnalyzedCfg();
    if (panel?.visible) void panel.webview.postMessage({ type: "changed" });
    else if (panel) missed = true;
    lensesChanged.fire();
  }

  /** The lenses a document had when its text last parsed. */
  const lastLenses = new WeakMap<vscode.TextDocument, vscode.CodeLens[]>();
  /**
   * A lens at each `#[kaa]` flow and datatype of a Rust file in an open folder,
   * or of any with none open, which shows its diagram, as RustRover's gutter
   * icon does.
   */
  async function lenses(
    document: vscode.TextDocument,
  ): Promise<vscode.CodeLens[]> {
    const { uri } = document;
    // Outside the open folders only the module trees would tell a source of
    // the workspace, and walking them on a jump into a dependency costs more
    // than a lens is worth.
    if (
      vscode.workspace.workspaceFolders?.length &&
      !vscode.workspace.getWorkspaceFolder(uri)
    )
      return [];
    const cfg =
      uri.scheme === "file"
        ? await analyzedCfg(uri.fsPath, (line) => log.appendLine(line))
        : "";
    const declared = await declaredRanges(document.getText(), cfg);
    // Text being typed seldom parses: lenses that vanished would make the code jump.
    if (declared === null) return lastLenses.get(document) ?? [];
    const lenses = declared
      .filter(([, , what]) => what.flow !== undefined || what.datatype)
      .map(([start]) => {
        const at = document.positionAt(start);
        return new vscode.CodeLens(new vscode.Range(at, at), {
          title: "Show Diagram",
          tooltip: "Show this item's kaalang diagram beside the code",
          command: "kaalang.showDiagramAt",
          arguments: [uri, at],
        });
      });
    lastLenses.set(document, lenses);
    return lenses;
  }

  function sourcesChanged(source: vscode.Uri | string, page = true): void {
    forgetReferences(source, page);
    if (page) changed();
  }
  /**
   * Whether a build wrote what a watcher reports: no Cargo target is there,
   * and a module file there has a watch of its own. A workspace not read yet
   * has its build directory where Cargo puts it by default.
   */
  function built(uri: vscode.Uri): boolean {
    return (
      /(^|\/)target\//.test(vscode.workspace.asRelativePath(uri, false)) ||
      inBuildDirectory(uri.fsPath)
    );
  }
  /** A source file appeared or disappeared, which may add or remove a Cargo target. */
  function sourceSetChanged(source: vscode.Uri): void {
    if (built(source)) return;
    forgetTargets();
    sourcesChanged(source);
  }
  const sources = vscode.workspace.createFileSystemWatcher("**/*.rs");
  /** Where Cargo finds targets: a folder removed or renamed is reported alone, without its files. */
  const folders = vscode.workspace.createFileSystemWatcher(
    "**/{tests,examples,benches,bin}{,/*}",
    false,
    true,
  );
  function targetFolderChanged(folder: vscode.Uri): void {
    // The source watcher reports a file.
    if (!folder.fsPath.endsWith(".rs") && !built(folder)) reread();
  }
  follow(vscode.window.activeTextEditor);
  context.subscriptions.push(
    log,
    { dispose: stopModuleWorker },
    watchModuleSources(sourcesChanged),
    watchOutsideManifests(reread),
    vscode.commands.registerCommand("kaalang.showDiagram", () =>
      show(vscode.ViewColumn.Active),
    ),
    vscode.commands.registerCommand("kaalang.showDiagramToSide", () =>
      show(vscode.ViewColumn.Beside),
    ),
    vscode.commands.registerCommand(
      "kaalang.showDiagramAt",
      async (uri: vscode.Uri, at: vscode.Position) => {
        await vscode.window.showTextDocument(uri, {
          selection: new vscode.Range(at, at),
        });
        show(vscode.ViewColumn.Beside);
      },
    ),
    lensesChanged,
    vscode.languages.registerCodeLensProvider(
      { language: "rust" },
      { onDidChangeCodeLenses: lensesChanged.event, provideCodeLenses: lenses },
    ),
    vscode.commands.registerCommand("kaalang.showSource", () => {
      if (source !== undefined) {
        return vscode.window.showTextDocument(source.document.uri, {
          viewColumn: source.viewColumn,
        });
      }
    }),
    vscode.window.onDidChangeActiveTextEditor(follow),
    // VS Code reports a selection moved by an edit in every editor of the
    // document, so another editor's would take the diagram over. The source's
    // own leaves a pending follow of another editor in place.
    vscode.window.onDidChangeTextEditorSelection(({ textEditor }) => {
      if (textEditor === source) {
        send();
      }
    }),
    // A save changes no text but reports a change too.
    vscode.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
      if (contentChanges.length > 0) {
        if (document.languageId === "rust" || knownModule(document.uri)) {
          edited.add(document);
          sourcesChanged(document.uri, document !== source?.document);
        }
        if (document === source?.document) {
          // A hidden page misses the edit, and with it any search it dropped.
          if (panel && !panel.visible) missed = true;
          send();
        }
      }
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (affectsCfg(event)) reconfigure();
      if (event.affectsConfiguration(SETTINGS))
        void panel?.webview.postMessage(settings());
    }),
    // Other extensions publish diagnostics too, for files the engine does not read.
    vscode.languages.onDidChangeDiagnostics(({ uris }) => {
      if (uris.some((uri) => uri.path.endsWith(".rs") || knownModule(uri)))
        changed();
    }),
    vscode.workspace.onDidChangeWorkspaceFolders(reconfigure),
    vscode.workspace.onDidCloseTextDocument((document) => {
      if (edited.has(document)) sourcesChanged(document.uri);
    }),
    vscode.workspace.onDidSaveTextDocument((document) => {
      if (document.languageId === "rust" || knownModule(document.uri)) {
        edited.delete(document);
        sourcesChanged(document.uri);
      }
    }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => {
      offered = false;
      reconfigure();
    }),
    manifests,
    sources,
    sources.onDidCreate(sourceSetChanged),
    sources.onDidChange((source) => {
      if (!built(source)) sourcesChanged(source);
    }),
    sources.onDidDelete(sourceSetChanged),
    folders,
    folders.onDidCreate(targetFolderChanged),
    folders.onDidDelete(targetFolderChanged),
    manifests.onDidCreate(reread),
    manifests.onDidChange(reread),
    manifests.onDidDelete(reread),
  );
}

/**
 * The webview's page. Its policy admits the blob URLs `webview.js` loads the
 * worker and the bindings' glue as, and inline styles: the SVG brings its own
 * `<style>`.
 */
function html(webview: vscode.Webview, out: vscode.Uri): string {
  const asset = (path: string) =>
    webview.asWebviewUri(vscode.Uri.joinPath(out, path)).toString();
  const csp = [
    "default-src 'none'",
    `style-src ${webview.cspSource} 'unsafe-inline'`,
    `script-src ${webview.cspSource} blob: 'wasm-unsafe-eval'`,
    "worker-src blob:",
    `connect-src ${webview.cspSource}`,
  ].join("; ");
  return `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta http-equiv="Content-Security-Policy" content="${csp}" />
    <link rel="stylesheet" href="${asset("page/page.css")}" />
    <style>
      html, body { height: 100%; margin: 0; padding: 0; }
    </style>
  </head>
  <body>
    <main
      id="page"
      data-worker="${asset("page/worker.js")}"
      data-glue="${asset("wasm/kaalang_js.mjs")}"
      data-module="${asset("wasm/kaalang_js_bg.wasm")}"
    ></main>
    <script type="module" src="${asset("webview.js")}"></script>
  </body>
</html>`;
}

/** The Markdown of the editor's hover at this place, empty when unavailable. */
async function hoverAt(uri: string, offset: number): Promise<string> {
  try {
    const document = await vscode.workspace.openTextDocument(
      vscode.Uri.parse(uri),
    );
    const position = document.positionAt(offset);
    if (document.offsetAt(position) !== offset) {
      return "";
    }
    const hovers =
      (await vscode.commands.executeCommand<vscode.Hover[] | undefined>(
        "vscode.executeHoverProvider",
        document.uri,
        position,
      )) ?? [];
    return hovers
      .flatMap((hover) => hover.contents)
      .map((part) => (typeof part === "string" ? part : part.value))
      .join("\n");
  } catch {
    return "";
  }
}

/**
 * Whether rust-analyzer, or the trust it needs, was offered since activation or
 * since trust was granted: once is enough.
 */
let offered = false;

/**
 * Offers rust-analyzer, which types and go-to actions need, when it is missing,
 * or the trust it needs to run in Restricted Mode, unless its settings let it
 * run there.
 */
async function offerRustAnalyzer(): Promise<void> {
  const trusted = vscode.workspace.isTrusted;
  const extension = vscode.extensions.getExtension(RUST_ANALYZER);
  if (
    offered ||
    (trusted ? extension !== undefined : extension?.isActive === true)
  ) {
    return;
  }
  offered = true;
  if (!trusted) {
    const trust = "Manage Workspace Trust";
    const choice = await vscode.window.showInformationMessage(
      "Types and go-to actions in the diagram need rust-analyzer, which does not run in Restricted Mode.",
      trust,
    );
    if (choice === trust) {
      await vscode.commands.executeCommand("workbench.trust.manage");
    }
    return;
  }
  const install = "Install";
  const choice = await vscode.window.showInformationMessage(
    "Types and go-to actions in the diagram need rust-analyzer.",
    install,
  );
  if (choice === install) {
    await vscode.commands.executeCommand(
      "workbench.extensions.installExtension",
      RUST_ANALYZER,
    );
  }
}
