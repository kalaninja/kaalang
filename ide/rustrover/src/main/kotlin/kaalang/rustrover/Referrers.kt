package kaalang.rustrover

import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.node.ObjectNode
import com.intellij.openapi.project.Project
import com.intellij.openapi.roots.ProjectRootManager
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.openapi.vfs.VirtualFileManager
import com.intellij.psi.PsiNameIdentifierOwner
import com.intellij.psi.util.PsiTreeUtil
import java.io.File
import java.nio.file.Path

/**
 * The page's `referrers` answer for the type named at `offset` of `uri` while it holds `text`: each
 * file of the workspace whose relationship targets lead to it, read once, in the crate RustRover
 * reads it in, with that crate's cfg set, the targets' offsets, and its place in the module tree.
 * RustRover's reference search finds no relationship target, so every target of the files the
 * module trees list as referring is resolved, as VS Code does behind a renamed import. Runs off the
 * UI thread: it waits for the page's module worker. `null` once a newer search makes `current`
 * false: the page drops an answer it no longer waits for. `null` too when the module trees fail:
 * the page keeps the cards it has. `null` too when `uri` holds another text: the page asks again
 * after the edit.
 */
fun referrers(
    project: Project,
    modules: Modules,
    uri: String,
    offset: Int,
    text: String,
    current: () -> Boolean,
): ObjectNode? {
    if (!current()) return null
    val answer =
        json.createObjectNode().apply {
            putObject("focus")
            putArray("files")
        }
    val focusFile = VirtualFileManager.getInstance().findFileByUrl(uri) ?: return answer
    // In another text the offset names something else.
    var held = true
    val (focus, focusRoot) =
        smartRead<Pair<Pair<String?, Int>, String?>?>(project) {
            val file = psiFile(project, focusFile) ?: return@smartRead null
            held = file.text == text
            if (!held) return@smartRead null
            val declaration =
                PsiTreeUtil.getParentOfType(
                    file.findElementAt(offset),
                    PsiNameIdentifierOwner::class.java,
                )
            declaration?.let { identity(it) to crateOf(file)?.rootModFile?.path }
        } ?: return answer.takeIf { held }
    val roots = smartRead(project) { cargoRoots(project) }
    if (!current()) return null
    val tree = modules.moduleTree(json.writeValueAsString(roots)) ?: return null

    /** The reading of `path` in the crate whose root is `root`, else its first. */
    fun reading(path: String, root: String?): JsonNode? {
        val all = tree["files"]?.get(path)?.toList().orEmpty()
        return all.firstOrNull { roots[it["target"].asInt()]["root"].asText() == root }
            ?: all.firstOrNull()
    }

    reading(canonical(focusFile.path), focusRoot)?.get("place")?.let {
        answer.withObject("focus").set<JsonNode>("place", it)
    }
    for (path in tree["referring"].orEmpty().map { it.asText() }) {
        if (!current()) return null
        val (file, text, root) =
            smartRead<Triple<VirtualFile, String, String?>?>(project) {
                val file = spelled(project, path) ?: return@smartRead null
                psiFile(project, file)?.let {
                    Triple(file, it.text, crateOf(it)?.rootModFile?.path)
                }
            } ?: continue
        val reading = reading(path, root) ?: continue
        val cfg = roots[reading["target"].asInt()]["cfg"].asText()
        val targets = modules.relationshipTargets(path, text, cfg) ?: continue
        val offsets =
            smartRead(project) {
                val read =
                    psiFile(project, file)?.takeIf { it.text == text }
                        ?: return@smartRead emptyList()
                targets.filter { target -> definitions(read, target).any { identity(it) == focus } }
            }
        if (offsets.isEmpty()) continue
        answer
            .withArray("files")
            .addObject()
            .put("uri", file.url)
            .put("text", text)
            .put("cfg", cfg)
            .apply {
                offsets.forEach(putArray("offsets")::add)
                reading["place"]?.let { set<JsonNode>("place", it) }
            }
    }
    return answer
}

private fun JsonNode?.orEmpty(): List<JsonNode> = this?.toList().orEmpty()

/**
 * The file at the real `path` as the project spells it. The module trees walk real paths, while a
 * project opened through a symlink, as `/tmp` on macOS, knows its files, their crates, and their
 * unsaved texts under the symlink.
 */
private fun spelled(project: Project, path: String): VirtualFile? {
    val file = Path.of(path)
    for (root in ProjectRootManager.getInstance(project).contentRoots) {
        val real = Path.of(canonical(root.path))
        if (!file.startsWith(real)) continue
        val relative = real.relativize(file).toString().replace(File.separatorChar, '/')
        return root.findFileByRelativePath(relative) ?: continue
    }
    return LocalFileSystem.getInstance().findFileByNioFile(file)
}
