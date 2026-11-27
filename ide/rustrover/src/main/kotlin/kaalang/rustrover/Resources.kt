package kaalang.rustrover

import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.impl.LoadTextUtil
import com.intellij.openapi.util.text.StringUtil
import com.intellij.openapi.vfs.LocalFileSystem
import java.io.File
import java.net.URI
import java.net.URLDecoder
import java.nio.file.Files
import java.nio.file.InvalidPathException
import java.nio.file.Path
import org.cef.browser.CefBrowser
import org.cef.browser.CefFrame
import org.cef.callback.CefCallback
import org.cef.handler.CefRequestHandlerAdapter
import org.cef.handler.CefResourceHandler
import org.cef.handler.CefResourceHandlerAdapter
import org.cef.handler.CefResourceRequestHandler
import org.cef.handler.CefResourceRequestHandlerAdapter
import org.cef.misc.BoolRef
import org.cef.misc.IntRef
import org.cef.misc.StringRef
import org.cef.network.CefRequest
import org.cef.network.CefResponse

/** The page's origin, which no network serves: [Resources] answers every request. */
const val ORIGIN = "https://kaalang.local"

/** The path the module trees know a file by: its real path, else as given. */
fun canonical(path: String): String =
    try {
        Path.of(path).toRealPath().toString()
    } catch (_: Exception) {
        path
    }

/**
 * Serves the page from the plugin's resources, the host's script and theme, and the file system as
 * the module trees walk it: `/fs/join`, `/fs/canonical`, and `/fs/read`, which reads a document
 * with its unsaved changes. The page stays on its origin. Nothing here waits for the IDE's lock:
 * the browser's resource thread serves every page of the IDE.
 */
class Resources(private val inject: String) : CefRequestHandlerAdapter() {
    override fun onBeforeBrowse(
        browser: CefBrowser?,
        frame: CefFrame?,
        request: CefRequest,
        userGesture: Boolean,
        isRedirect: Boolean,
    ): Boolean = !request.url.startsWith("$ORIGIN/")

    override fun getResourceRequestHandler(
        browser: CefBrowser?,
        frame: CefFrame?,
        request: CefRequest,
        isNavigation: Boolean,
        isDownload: Boolean,
        requestInitiator: String?,
        disableDefaultHandling: BoolRef?,
    ): CefResourceRequestHandler? {
        if (!request.url.startsWith("$ORIGIN/")) return null
        return object : CefResourceRequestHandlerAdapter() {
            override fun getResourceHandler(
                browser: CefBrowser?,
                frame: CefFrame?,
                request: CefRequest,
            ) = serve(URI.create(request.url))
        }
    }

    private fun serve(uri: URI): CefResourceHandler {
        val query =
            (uri.rawQuery ?: "")
                .split('&')
                .filter { it.isNotEmpty() }
                .associate {
                    val (key, value) = it.split('=', limit = 2) + ""
                    key to URLDecoder.decode(value, Charsets.UTF_8)
                }
        return try {
            when (val path = uri.path) {
                "/host.js" ->
                    Answer.text("window.kaalangSend = (message) => { $inject };", "text/javascript")
                "/theme.css" -> Answer.text(themeCss(), "text/css")
                "/fs/join" -> Answer.text(join(query.getValue("parent"), query.getValue("parts")))
                "/fs/canonical" ->
                    realFile(Path.of(query.getValue("path")))?.let { Answer.text(it) }
                        ?: Answer.missing()
                "/fs/read" -> Answer.text(read(Path.of(query.getValue("path"))))
                else -> resource(path)
            }
        } catch (_: Exception) {
            Answer.missing()
        }
    }

    /**
     * A path as rustc joins a module's: from the parent's directory, keeping `..` for the file
     * system. A part no path can hold, as `a:b.rs` on Windows, still joins, and names no file.
     */
    private fun join(parent: String, parts: String): String {
        val names = json.readTree(parts).map { it.asText() }
        return try {
            names.fold(Path.of(parent).parent) { file, part -> file.resolve(part) }.toString()
        } catch (_: InvalidPathException) {
            (listOf(parent.substringBeforeLast(File.separatorChar)) + names).joinToString(
                File.separator,
            )
        }
    }

    private fun realFile(path: Path): String? =
        if (Files.isRegularFile(path)) path.toRealPath().toString() else null

    /**
     * The text the editor's engine reads, with its unsaved changes and LF line ends. `path` is
     * real, and an editor may hold the file through a symlink.
     */
    private fun read(path: Path): String {
        val documents = FileDocumentManager.getInstance()
        val unsaved =
            documents.unsavedDocuments.firstOrNull { document ->
                documents.getFile(document)?.let { canonical(it.path) } == path.toString()
            }
        if (unsaved != null) return unsaved.immutableCharSequence.toString()
        val file =
            LocalFileSystem.getInstance().findFileByNioFile(path)
                ?: return StringUtil.convertLineSeparators(Files.readString(path))
        return LoadTextUtil.loadText(file).toString()
    }

    private fun resource(path: String): CefResourceHandler {
        val bytes =
            javaClass.getResourceAsStream("/web$path")?.use { it.readBytes() }
                ?: return Answer.missing()
        val type =
            when (path.substringAfterLast('.')) {
                "html" -> "text/html"
                "js" -> "text/javascript"
                "css" -> "text/css"
                "wasm" -> "application/wasm"
                else -> "application/octet-stream"
            }
        return Answer(bytes, type, 200)
    }
}

/** A whole answer held in memory. */
private class Answer(
    private val data: ByteArray,
    private val type: String,
    private val status: Int,
) : CefResourceHandlerAdapter() {
    private var position = 0

    override fun open(
        request: CefRequest?,
        handleRequest: BoolRef,
        callback: CefCallback?,
    ): Boolean {
        handleRequest.set(true)
        return true
    }

    override fun processRequest(request: CefRequest?, callback: CefCallback): Boolean {
        callback.Continue()
        return true
    }

    override fun getResponseHeaders(response: CefResponse, length: IntRef, redirect: StringRef?) {
        response.mimeType = type
        response.status = status
        length.set(data.size)
    }

    override fun readResponse(
        out: ByteArray,
        wanted: Int,
        read: IntRef,
        callback: CefCallback?,
    ): Boolean {
        if (position >= data.size) {
            read.set(0)
            return false
        }
        val count = minOf(wanted, data.size - position)
        data.copyInto(out, 0, position, position + count)
        position += count
        read.set(count)
        return true
    }

    companion object {
        fun text(text: String, type: String = "text/plain") =
            Answer(text.toByteArray(), "$type; charset=utf-8", 200)

        fun missing() = Answer(ByteArray(0), "text/plain", 404)
    }
}
