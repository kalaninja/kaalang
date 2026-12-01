package kaalang.rustrover

import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.node.NullNode
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * The bindings' module trees and relationship targets, which the page's module worker computes for
 * the host: only the browser runs the bindings. A call blocks its thread until the answer, so it
 * never runs on the UI thread or under a read action, which would hold off every write as long.
 */
class Modules(private val post: (JsonNode) -> Unit) {
    private val pending = ConcurrentHashMap<Int, CompletableFuture<JsonNode>>()
    private val next = AtomicInteger()
    /** Once the page has gone, nothing answers. */
    @Volatile private var closed = false
    /** Every file the last module trees read, by real path. */
    @Volatile private var known = emptySet<String>()
    /**
     * Each referring file's relationship targets, with the text and cfg set they were read from: a
     * search parses again only a file that changed.
     */
    private val read = ConcurrentHashMap<String, Triple<String, String, List<Int>>>()

    /**
     * The module trees of the Cargo targets `roots`, `null` when the worker failed or the page
     * went.
     */
    fun moduleTree(roots: String): JsonNode? =
        call("moduleTree", roots)?.let(json::readTree)?.also { tree ->
            known = tree["files"]?.fieldNames()?.asSequence()?.toSet().orEmpty()
        }

    /**
     * Whether the trees read the file at `path`: a `#[path]` module may have any extension, and an
     * edit of it changes the trees too.
     */
    fun knows(path: String): Boolean = canonical(path) in known

    /**
     * The relationship targets of `text` at `path` under `cfg`, read once while they stay; `null`
     * when the worker failed or the page went.
     */
    fun relationshipTargets(path: String, text: String, cfg: String): List<Int>? {
        read[path]?.let { (kept, keptCfg, targets) ->
            if (kept == text && keptCfg == cfg) return targets
        }
        return call("relationshipTargets", text, cfg)
            ?.let(json::readTree)
            ?.map { it.asInt() }
            ?.also { read[path] = Triple(text, cfg, it) }
    }

    /**
     * The bindings' answer to `name` as text, or `null` when the worker failed or the page went.
     */
    fun call(name: String, vararg args: String): String? {
        val id = next.incrementAndGet()
        val answer = CompletableFuture<JsonNode>()
        pending[id] = answer
        if (closed) return null.also { pending.remove(id) }
        post(job(id, name).apply { args.forEach { withArray("args").add(it) } })
        return try {
            answer.get(1, TimeUnit.MINUTES).takeIf { it.isTextual }?.asText()
        } catch (_: Exception) {
            null
        } finally {
            pending.remove(id)
        }
    }

    /** Takes the worker's answer. */
    fun answer(id: Int, answer: JsonNode) {
        pending[id]?.complete(answer)
    }

    /** Ends every pending call and every later one: the page has gone. */
    fun cancel() {
        closed = true
        for (answer in pending.values) answer.complete(NullNode.instance)
    }

    /** Forgets what the trees read of `path`, or of every file. */
    fun forget(path: String?) {
        if (path == null) read.clear()
        post(job(0, "forget").apply { withArray("args").add(path) })
    }

    private fun job(id: Int, name: String) =
        message("modules").put("id", id).put("name", name).also { it.putArray("args") }
}
