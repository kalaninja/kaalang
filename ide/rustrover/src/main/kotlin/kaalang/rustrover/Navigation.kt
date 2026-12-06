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
import com.intellij.openapi.fileEditor.ex.IdeDocumentHistory
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.popup.JBPopupFactory
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiElement
import com.intellij.ui.dsl.listCellRenderer.textListCellRenderer

/** Runs `go` as a navigation, so that the IDE's Back returns to where it started. */
private fun navigation(project: Project, go: () -> Unit) =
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

/** Selects `start` to `end` of `file` once its editor has opened. */
fun select(project: Project, file: VirtualFile, start: Int, end: Int) =
    navigation(project) {
        FileEditorManager.getInstance(project)
            .requestOpenTextEditor(
                OpenFileDescriptor(project, file, start),
                FileEditorOpenRequest.withFocus(true),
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

/** Opens `choices`, offering a choice when there are several, or says that none was found. */
fun open(project: Project, choices: List<Choice>, editor: Editor?, none: String) {
    fun go(choice: Choice) =
        navigation(project) {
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
