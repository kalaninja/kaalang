package kaalang.rustrover

import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.databind.node.ObjectNode
import com.intellij.ide.ui.LafManagerListener
import com.intellij.openapi.Disposable
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.application.ReadAction
import com.intellij.openapi.components.BaseState
import com.intellij.openapi.components.RoamingType
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.SimplePersistentStateComponent
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.components.service
import com.intellij.openapi.diagnostic.ControlFlowException
import com.intellij.openapi.diagnostic.logger
import com.intellij.openapi.editor.Document
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.editor.EditorFactory
import com.intellij.openapi.editor.colors.EditorColorsListener
import com.intellij.openapi.editor.colors.EditorColorsManager
import com.intellij.openapi.editor.event.CaretEvent
import com.intellij.openapi.editor.event.CaretListener
import com.intellij.openapi.editor.event.DocumentEvent
import com.intellij.openapi.editor.event.DocumentListener
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.FileEditorManagerEvent
import com.intellij.openapi.fileEditor.FileEditorManagerListener
import com.intellij.openapi.fileEditor.TextEditor
import com.intellij.openapi.fileEditor.ex.IdeDocumentHistory
import com.intellij.openapi.project.DumbModeBlockedFunctionality
import com.intellij.openapi.project.DumbService
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectFileIndex
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.vfs.VirtualFileManager
import com.intellij.openapi.vfs.newvfs.BulkFileListener
import com.intellij.openapi.vfs.newvfs.events.VFileContentChangeEvent
import com.intellij.openapi.vfs.newvfs.events.VFileCopyEvent
import com.intellij.openapi.vfs.newvfs.events.VFileCreateEvent
import com.intellij.openapi.vfs.newvfs.events.VFileDeleteEvent
import com.intellij.openapi.vfs.newvfs.events.VFileEvent
import com.intellij.openapi.vfs.newvfs.events.VFileMoveEvent
import com.intellij.openapi.vfs.newvfs.events.VFilePropertyChangeEvent
import com.intellij.psi.PsiFile
import com.intellij.psi.PsiManager
import com.intellij.ui.jcef.JBCefBrowser
import com.intellij.ui.jcef.JBCefBrowserBase
import com.intellij.ui.jcef.JBCefJSQuery
import com.intellij.util.concurrency.AppExecutorUtil
import com.intellij.util.ui.update.Activatable
import com.intellij.util.ui.update.UiNotifyConnector
import java.util.concurrent.CancellationException
import java.util.concurrent.Executor
import javax.swing.JComponent
import org.rust.cargo.project.model.CargoProject
import org.rust.cargo.project.model.CargoProjectsService
import org.rust.lang.core.macros.MacroExpansionTaskListener

val json = ObjectMapper()

fun message(type: String): ObjectNode = json.createObjectNode().put("type", type)

/**
 * The view the page last sent, as its JSON, one for every project. It suits this machine's screen,
 * so it never roams.
 */
@Service
@State(name = "kaalang", storages = [Storage("kaalang.xml", roamingType = RoamingType.DISABLED)])
class KeptView : SimplePersistentStateComponent<KeptView.Data>(Data()) {
    class Data : BaseState() {
        var view by string()
    }
}

/**
 * The session the project's page last sent, kept until the project closes: the IDE moves the
 * diagram into another window as a new tab with a new page.
 */
@Service(Service.Level.PROJECT)
class KeptSession {
    var session: JsonNode? = null
}

/**
 * Whether `file` is one of `project`'s sources, which the diagram follows, not what a build writes.
 */
fun inSources(project: Project, file: VirtualFile?): Boolean =
    file != null && file.isValid && ProjectFileIndex.getInstance(project).isInContent(file)

/** The PSI of `file`, `null` once it is deleted, which the platform reports as an error. */
fun psiFile(project: Project, file: VirtualFile): PsiFile? =
    file.takeIf { it.isValid }?.let { PsiManager.getInstance(project).findFile(it) }

/**
 * The shared page in a browser, following the last Rust editor of the project that was active: it
 * hands the page that editor's text and cursor with the cfg set RustRover reads it with, carries
 * out a click with the IDE's navigation, and answers what the page asks of the engine: the wires'
 * types and the files that refer to a type.
 */
class DiagramView(private val project: Project, parent: Disposable, file: DiagramFile) :
    Disposable {
    private val browser =
        JBCefBrowser().apply { setProperty(JBCefBrowserBase.Properties.NO_CONTEXT_MENU, true) }
    private val query = JBCefJSQuery.create(browser as JBCefBrowserBase)
    private val modules = Modules(::post)
    private var ready = false
    /**
     * Whether the page shows: a tab under another one or in a hidden split would draw and search
     * for nobody. A deselected editor can still show, in a split of its own.
     */
    private var visible = true
    /** Whether the page missed a `changed` while hidden. */
    private var missed = false
    /** The URI, document, and stamp whose text the page has. */
    private var sent: Triple<String, Document, Long>? = null
    private var source by file::followed
    /** The document this page last followed: another page of the diagram may set `source` first. */
    private var followedDocument = source?.document
    private var latest by file::latest
    /** A newer click, Back or Forward, or another document overtakes a pending go-to. */
    private var clicks = 0
    /** A newer search for referrers overtakes a running one. */
    @Volatile private var searches = 0
    /** Runs one search at a time, so that searches waiting for indexing hold no thread each. */
    private val searching =
        AppExecutorUtil.createBoundedApplicationPoolExecutor("Kaalang referrers", 1)
    /** A burst of caret moves and edits, handed on once the UI thread is free. */
    private var flushing = false
    private var unsent = false
    private val edited = linkedSetOf<String>()

    val component: JComponent
        get() = browser.component

    init {
        Disposer.register(parent, this)
        Disposer.register(this, browser)
        Disposer.register(this, query)
        query.addHandler { message ->
            receive(json.readTree(message))
            null
        }
        browser.jbCefClient.addRequestHandler(
            Resources(query.inject("message")),
            browser.cefBrowser,
        )
        browser.loadURL("$ORIGIN/index.html")
        Disposer.register(
            this,
            UiNotifyConnector.installOn(
                browser.component,
                object : Activatable {
                    override fun showNotify() = shown(true)

                    override fun hideNotify() = shown(false)
                },
                true,
            ),
        )
        listen()
        follow(FileEditorManager.getInstance(project).selectedTextEditor)
    }

    override fun dispose() = modules.cancel()

    /** Shows or hides the page; shown, it gets the document and a change it missed. */
    private fun shown(showing: Boolean) {
        if (showing == visible) return
        visible = showing
        if (!showing) return
        if (missed) changed()
        send()
    }

    private fun post(message: JsonNode) {
        browser.cefBrowser.executeJavaScript("kaalangReceive($message)", ORIGIN, 0)
    }

    private fun receive(message: JsonNode) {
        when (message.string("type")) {
            "modules" -> modules.answer(message.int("id"), message["answer"])
            "target" -> target(message)
            "types" -> types(message)
            "referrers" -> {
                val search = ++searches
                background(searching) {
                    val current = { search == searches }
                    referrers(
                            project,
                            modules,
                            message.string("uri"),
                            message.int("offset"),
                            message.string("text"),
                            current,
                        )
                        ?.let {
                            post(it.put("type", "referrers").set<JsonNode>("id", message["id"]))
                        }
                }
            }
            else ->
                ApplicationManager.getApplication()
                    .invokeLater(
                        {
                            when (message.string("type")) {
                                "ready" -> {
                                    ready = true
                                    // A page started anew has no text.
                                    sent = null
                                    // Before the document, so that the first diagram shows in it.
                                    settings()
                                    val kept = service<KeptView>().state.view
                                    val view = kept?.let {
                                        runCatching { json.readTree(it) }.getOrNull()
                                    }
                                    post(message("view").set<JsonNode>("view", view))
                                    val session = project.service<KeptSession>().session
                                    post(message("session").set<JsonNode>("session", session))
                                    send()
                                }
                                "view" ->
                                    service<KeptView>().state.view = message["view"].toString()
                                "session" ->
                                    project.service<KeptSession>().session = message["session"]
                                // Under a fractional display scale, JCEF copies less than
                                // changed to the screen, which keeps a larger diagram's edges.
                                "drawn" -> browser.cefBrowser.invalidate()
                                // The editor's history overtakes a pending go-to.
                                "back" -> {
                                    ++clicks
                                    val history = IdeDocumentHistory.getInstance(project)
                                    if (history.isBackAvailable) {
                                        fromCode(project, code(), history::back)
                                    }
                                }
                                "forward" -> {
                                    ++clicks
                                    val history = IdeDocumentHistory.getInstance(project)
                                    if (history.isForwardAvailable) {
                                        fromCode(project, code(), history::forward)
                                    }
                                }
                                else -> navigate(message)
                            }
                        },
                        ModalityState.any(),
                        project.disposed,
                    )
        }
    }

    private fun listen() {
        val bus = project.messageBus.connect(this)
        bus.subscribe(
            FileEditorManagerListener.FILE_EDITOR_MANAGER,
            object : FileEditorManagerListener {
                override fun selectionChanged(event: FileEditorManagerEvent) =
                    follow((event.newEditor as? TextEditor)?.editor)
            },
        )
        bus.subscribe(
            CargoProjectsService.CARGO_PROJECTS_TOPIC,
            object : CargoProjectsService.CargoProjectsListener {
                override fun cargoProjectsUpdated(
                    service: CargoProjectsService,
                    projects: Collection<CargoProject>,
                ) = ApplicationManager.getApplication().invokeLater { changed() }
            },
        )
        // RustRover resolves more once it has expanded the workspace's macros.
        bus.subscribe(
            MacroExpansionTaskListener.MACRO_EXPANSION_TASK_TOPIC,
            object : MacroExpansionTaskListener {
                override fun onMacroExpansionTaskFinished() =
                    ApplicationManager.getApplication().invokeLater { changed() }
            },
        )
        bus.subscribe(
            VirtualFileManager.VFS_CHANGES,
            object : BulkFileListener {
                /**
                 * Whether the batch deletes what can change any module tree: a deleted file leaves
                 * the index before `after`.
                 */
                private var deleting = false

                override fun before(events: List<VFileEvent>) {
                    deleting = events.any {
                        it is VFileDeleteEvent && followed(it.file) && reshapes(it)
                    }
                }

                override fun after(events: List<VFileEvent>) {
                    val ours = events.filter { event ->
                        when (event) {
                            is VFileDeleteEvent -> false
                            is VFileMoveEvent ->
                                inSources(project, event.file) ||
                                    inSources(project, event.oldParent)
                            is VFileCopyEvent -> inSources(project, event.newParent)
                            // A save writes what the documents already hold.
                            else -> !event.isFromSave && followed(event.file)
                        }
                    }
                    if (deleting || ours.any { it !is VFileContentChangeEvent && reshapes(it) }) {
                        modules.forget(null)
                        changed()
                        // A rename or move keeps the editor, under another URI.
                        later(send = true)
                        return
                    }
                    val sources = ours.filter { it.path.endsWith(".rs") || modules.knows(it.path) }
                    if (sources.isEmpty()) return
                    sources.forEach { modules.forget(canonical(it.path)) }
                    changed()
                }
            },
        )
        val application = ApplicationManager.getApplication().messageBus.connect(this)
        application.subscribe(LafManagerListener.TOPIC, LafManagerListener { restyle() })
        application.subscribe(EditorColorsManager.TOPIC, EditorColorsListener { restyle() })
        application.subscribe(
            DiagramSettings.CHANGED,
            DiagramSettings.Listener { if (ready) settings() },
        )
        val events = EditorFactory.getInstance().eventMulticaster
        events.addCaretListener(
            object : CaretListener {
                override fun caretPositionChanged(event: CaretEvent) {
                    if (event.editor == source) later(send = true)
                }
            },
            this,
        )
        events.addDocumentListener(
            object : DocumentListener {
                override fun documentChanged(event: DocumentEvent) {
                    val file = FileDocumentManager.getInstance().getFile(event.document) ?: return
                    val rustSource = file.extension == "rs" && inSources(project, file)
                    if (!rustSource && !modules.knows(file.path)) return
                    val own = event.document == source?.document
                    edited += file.path
                    later(send = own)
                    // The page sees an edit of its own text, unless it is hidden.
                    if (!own || !visible) changed()
                }
            },
            this,
        )
    }

    /**
     * Whether a change of `file` can change a module tree: a source, or a module read outside them.
     */
    private fun followed(file: VirtualFile?) =
        inSources(project, file) || file != null && modules.knows(file.path)

    /**
     * Whether creating, deleting, or moving what `event` names can change any module tree: a `.rs`
     * file, a file the trees read, or a directory, which is reported alone, without the files in
     * it.
     */
    private fun reshapes(event: VFileEvent): Boolean {
        val directory =
            if (event is VFileCreateEvent) event.isDirectory else event.file?.isDirectory == true
        val old =
            when (event) {
                is VFileMoveEvent -> event.oldPath
                is VFilePropertyChangeEvent -> event.oldPath
                else -> null
            }
        return directory ||
            listOfNotNull(event.path, old).any { it.endsWith(".rs") || modules.knows(it) }
    }

    /**
     * Hands on a burst once: one text for every caret of a multi-caret edit, one forget per file.
     */
    private fun later(send: Boolean) {
        unsent = unsent || send
        if (flushing) return
        flushing = true
        ApplicationManager.getApplication()
            .invokeLater(
                {
                    flushing = false
                    edited.forEach { modules.forget(canonical(it)) }
                    edited.clear()
                    if (unsent) {
                        unsent = false
                        send()
                    }
                },
                ModalityState.any(),
                project.disposed,
            )
    }

    /** Follows a Rust editor of the project's sources. */
    private fun follow(editor: Editor?) {
        // Another document overtakes a pending go-to, as a click does.
        if (editor != null && editor.document != followedDocument) ++clicks
        val file = editor?.virtualFile ?: return
        if (file.extension != "rs" || !inSources(project, file)) return
        source = editor
        followedDocument = editor.document
        send()
    }

    /** Hands the page the document, as on every change. */
    private fun send() {
        code()?.let { editor ->
            editor.virtualFile?.let {
                latest = Triple(it, editor.document, editor.caretModel.offset)
            }
        }
        val (file, document, caret) = latest ?: return
        if (!ready || !visible || !file.isValid) return
        val shown = Triple(file.url, document, document.modificationStamp)
        // A caret move sends only the caret.
        val known = shown == sent
        sent = shown
        post(
            message("document")
                .put("uri", file.url)
                .apply { if (!known) put("text", document.text) }
                .put("cursor", caret)
                // `target` answers only after indexing.
                .put("waitForTarget", analyzed(project, file) && !DumbService.isDumb(project)),
        )
    }

    /**
     * Answers a question for the cfg set RustRover reads a document with, and the kaalang version
     * its crate uses.
     */
    private fun target(message: JsonNode) {
        val uri = message.string("uri")
        // A page waiting for the set draws without one rather than not at all, whatever fails.
        ReadAction.nonBlocking<Pair<String, String?>> {
                logFailure("" to null) {
                    val crate = file(uri)?.let { psiFile(project, it) }?.let(::crateOf)
                    cfgOf(crate) to kaalangOf(crate)
                }
            }
            .inSmartMode(project)
            .withDocumentsCommitted(project)
            .expireWith(this)
            .finishOnUiThread(ModalityState.any()) { (cfg, kaalang) ->
                post(
                    message("target")
                        .set<ObjectNode>("id", message["id"])
                        .put("cfg", cfg)
                        .put("kaalang", kaalang),
                )
            }
            .submit(AppExecutorUtil.getAppExecutorService())
            .onError { post(message("target").set<ObjectNode>("id", message["id"]).put("cfg", "")) }
    }

    /**
     * Tells the page that the engine may answer otherwise: RustRover changes the set as it loads
     * the workspace, and resolves more as it expands macros. The page asks again once changes
     * pause, and sees an edit of the text it follows by itself.
     */
    private fun changed() {
        missed = !visible
        if (ready && visible) post(message("changed"))
    }

    private fun settings() {
        val state = service<DiagramSettings>().state
        post(
            message("settings")
                .put("style", state.style.name.lowercase())
                .put("theme", state.theme.name.lowercase()),
        )
    }

    private fun restyle() {
        browser.cefBrowser.executeJavaScript(
            "document.getElementById('theme').href = '/theme.css?' + Date.now()",
            ORIGIN,
            0,
        )
    }

    private fun types(message: JsonNode) {
        val uri = message.string("uri")
        val offsets = message["offsets"].map { it.asInt() }
        val captures = message["captures"]?.map(::ints).orEmpty()
        // Not `smartRead`, which holds a thread while RustRover indexes.
        ReadAction.nonBlocking<Map<Int, String?>> {
                logFailure(emptyMap()) {
                    val psi =
                        file(uri)?.let { psiFile(project, it) } ?: return@nonBlocking emptyMap()
                    offsets.withIndex().associate { (index, offset) ->
                        offset to wireType(psi, offset, captures.getOrElse(index) { emptyList() })
                    }
                }
            }
            .inSmartMode(project)
            .withDocumentsCommitted(project)
            .expireWith(this)
            // The page keeps only the latest list's answer.
            .coalesceBy(this, "types")
            .finishOnUiThread(ModalityState.any()) { types ->
                val answer = message("types").set<ObjectNode>("id", message["id"])
                val found = answer.putObject("types")
                for ((offset, type) in types) found.put(offset.toString(), type)
                post(answer)
            }
            .submit(AppExecutorUtil.getAppExecutorService())
    }

    /** Carries out a click: a range to select, or a go-to the engine resolves. */
    private fun navigate(message: JsonNode) {
        val click = ++clicks
        val file = file(message.string("uri")) ?: return
        val documents = FileDocumentManager.getInstance()
        val document = documents.getDocument(file) ?: return
        // A click on a diagram of another text would lead astray.
        if (message["text"]?.let { it.asText() != document.text } == true) return
        val origin = message["origin"]
        if (
            origin != null &&
                file(origin.string("uri"))?.let(documents::getDocument)?.text !=
                    origin.string("text")
        ) {
            return
        }
        if (message.string("type") == "reveal") {
            val (start, end) = message.int("start") to message.int("end")
            if (start in 0..end && end <= document.textLength) {
                select(project, file, start, end, code())
            }
            return
        }
        // A go-to that waited for indexing would jump minutes after the click.
        if (DumbService.isDumb(project)) {
            DumbService.getInstance(project)
                .showDumbModeNotificationForFunctionality(
                    "Navigation is not available, analyzing the project…",
                    DumbModeBlockedFunctionality.GotoDeclaration,
                )
            return
        }
        val offset = message.int("offset").takeIf { it in 0..document.textLength } ?: return
        val definition = message.string("type") == "definition"
        val captures = message["captures"]?.let(::ints).orEmpty()
        // An edit while the go-to waits for indexing moves what `offset` points at.
        val stamp = document.modificationStamp
        ReadAction.nonBlocking<List<Choice>> {
                logFailure(emptyList()) {
                    val psi = psiFile(project, file) ?: return@nonBlocking emptyList()
                    choices(
                        if (definition) definitions(psi, offset)
                        else typeDeclarations(psi, offset, captures, message["name"]?.asText()),
                    )
                }
            }
            .inSmartMode(project)
            .withDocumentsCommitted(project)
            .expireWith(this)
            .finishOnUiThread(ModalityState.defaultModalityState()) { found ->
                if (click != clicks || document.modificationStamp != stamp) {
                    return@finishOnUiThread
                }
                val none = if (definition) "No definition found." else "No type definition found."
                open(project, found.filter { it.file.isValid }, code(), none)
            }
            .submit(AppExecutorUtil.getAppExecutorService())
    }

    /** The editor of the code the diagram follows, while it is open. */
    private fun code() = source?.takeUnless { it.isDisposed }

    private fun background(executor: Executor, task: () -> Unit) = executor.execute {
        try {
            task()
        } catch (e: Exception) {
            // The page asks again after the next change.
            if (e !is ControlFlowException) logger<DiagramView>().warn(e)
        }
    }

    private fun file(uri: String): VirtualFile? =
        VirtualFileManager.getInstance().findFileByUrl(uri)
}

/**
 * What `read` gives, or `fallback` once the engine fails it: the platform reports a failure thrown
 * out of a non-blocking read as an IDE error. A cancellation goes through, so that the read runs
 * again.
 */
private inline fun <T> logFailure(fallback: T, read: () -> T): T =
    try {
        read()
    } catch (e: Exception) {
        if (e is ControlFlowException || e is CancellationException) throw e
        logger<DiagramView>().warn(e)
        fallback
    }

private fun JsonNode.string(key: String): String = get(key).asText()

private fun JsonNode.int(key: String): Int = get(key).asInt()

/** The numbers of an array, none for anything else. */
private fun ints(node: JsonNode): List<Int> =
    if (node.isArray) node.map { it.asInt() } else emptyList()
