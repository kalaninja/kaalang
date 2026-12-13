package kaalang.rustrover

import com.intellij.codeInsight.hint.HintManager
import com.intellij.ide.util.PsiNavigationSupport
import com.intellij.navigation.NavigationItem
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.command.CommandProcessor
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.FileEditorOpenRequest
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.fileEditor.TextEditor
import com.intellij.openapi.fileEditor.ex.FileEditorManagerEx
import com.intellij.openapi.fileEditor.ex.IdeDocumentHistory
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.popup.JBPopupFactory
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiElement
import com.intellij.ui.dsl.listCellRenderer.textListCellRenderer
import com.intellij.util.concurrency.AppExecutorUtil
import java.util.concurrent.TimeUnit

/**
 * Runs `then` once the window of the code `editor` shows is current, the focus with it: the IDE's
 * history records the current window's file as the place a navigation leaves, and a click into the
 * diagram makes that the diagram.
 */
fun fromCode(project: Project, editor: Editor?, then: () -> Unit) {
    val manager = FileEditorManagerEx.getInstanceEx(project)
    val file = editor?.virtualFile ?: return then()
    val window =
        manager.windows.firstOrNull { window ->
            window.getComposite(file)?.allEditors.orEmpty().any {
                (it as? TextEditor)?.editor == editor
            }
        } ?: return then()
    // The window may show another file over the code, one of std's say: the reader stands there.
    if (window.selectedFile is DiagramFile) {
        // As a navigation, the switch would leave the diagram in the history.
        CommandProcessor.getInstance()
            .executeCommand(
                project,
                {
                    IdeDocumentHistory.getInstance(project)
                        .reallyExcludeCurrentCommandAsNavigation()
                    window.setSelectedComposite(file, false)
                },
                null,
                null,
            )
    }
    // A diagram in a window of its own keeps the IDE's current file until the focus leaves its
    // window: as a file opened with the focus does, the code's window comes to the front.
    window.setAsCurrentWindow(true)
    window.toFront()
    // The IDE takes the window's file for the current one a moment later.
    val until = System.nanoTime() + TimeUnit.SECONDS.toNanos(1)
    fun whenCurrent() {
        if (manager.currentFile !is DiagramFile || System.nanoTime() > until) return then()
        AppExecutorUtil.getAppScheduledExecutorService()
            .schedule(
                {
                    ApplicationManager.getApplication().invokeLater(::whenCurrent, project.disposed)
                },
                10,
                TimeUnit.MILLISECONDS,
            )
    }
    whenCurrent()
}

/** Runs `go` as a navigation from the code `from` shows, so that the IDE's Back returns there. */
private fun navigation(project: Project, from: Editor?, go: () -> Unit) =
    fromCode(project, from) {
        CommandProcessor.getInstance()
            .executeCommand(
                project,
                {
                    IdeDocumentHistory.getInstance(project).includeCurrentCommandAsNavigation()
                    go()
                },
                "Go to Diagram Element",
                null,
            )
    }

/**
 * Selects `start` to `end` of `file` once its editor has opened; Back returns to the code `from`
 * shows.
 */
fun select(project: Project, file: VirtualFile, start: Int, end: Int, from: Editor?) =
    navigation(project, from) {
        FileEditorManager.getInstance(project)
            .requestOpenTextEditor(
                OpenFileDescriptor(project, file, start),
                FileEditorOpenRequest.withFocus(true).withReuseOpen(true),
            )
            .thenAccept { editor ->
                ApplicationManager.getApplication().invokeLater {
                    editor?.takeUnless { it.isDisposed }?.selectionModel?.setSelection(start, end)
                }
            }
    }

/**
 * A target as a choice lists it, read off the UI thread with the targets: a list of PSI elements
 * would hand one to the platform's data context on the UI thread, which the platform reports as an
 * error, and a presentation can read the index, which would block that thread.
 */
class Choice(val text: String, val file: VirtualFile, val offset: Int)

/** The choices `targets` offer, read under the read action that found them. */
fun choices(targets: List<PsiElement>): List<Choice> = targets.mapNotNull { target ->
    val file = target.containingFile?.virtualFile ?: return@mapNotNull null
    val text =
        (target as? NavigationItem)?.presentation?.presentableText
            ?: target.text.lineSequence().first()
    Choice(text, file, target.textOffset)
}

/**
 * Opens `choices` from the code `editor` shows, offering a choice when there are several, or says
 * in `editor` that none was found.
 */
fun open(project: Project, choices: List<Choice>, editor: Editor?, none: String) {
    fun go(choice: Choice) =
        navigation(project, editor) {
            PsiNavigationSupport.getInstance()
                .createNavigatable(project, choice.file, choice.offset)
                .navigate(true)
        }
    when (choices.size) {
        0 -> editor?.let { HintManager.getInstance().showInformationHint(it, none) }
        1 -> go(choices.single())
        else ->
            JBPopupFactory.getInstance()
                .createPopupChooserBuilder(choices)
                .setRenderer(textListCellRenderer { it.text })
                .setItemChosenCallback(::go)
                .createPopup()
                .showInFocusCenter()
    }
}
