package kaalang.rustrover

import com.intellij.codeInsight.daemon.LineMarkerInfo
import com.intellij.codeInsight.daemon.LineMarkerProvider
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.editor.Document
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.editor.markup.GutterIconRenderer
import com.intellij.openapi.fileEditor.FileEditor
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.FileEditorOpenMode
import com.intellij.openapi.fileEditor.FileEditorOpenRequest
import com.intellij.openapi.fileEditor.FileEditorPolicy
import com.intellij.openapi.fileEditor.FileEditorProvider
import com.intellij.openapi.fileEditor.FileEditorState
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.IconLoader
import com.intellij.openapi.util.UserDataHolderBase
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.psi.PsiElement
import com.intellij.testFramework.LightVirtualFile
import com.intellij.ui.components.JBLabel
import com.intellij.ui.jcef.JBCefApp
import java.beans.PropertyChangeListener
import javax.swing.JComponent
import javax.swing.SwingConstants
import org.rust.lang.core.psi.ext.RsNameIdentifierOwner
import org.rust.lang.core.psi.ext.RsOuterAttributeOwner
import org.rust.lang.core.psi.ext.isEnabledByCfg
import org.rust.lang.core.psi.ext.queryAttributes

// The diagram is an editor tab of its own, as VS Code's panel is: the IDE puts
// it beside the code, alone, or in another window, and it follows the last
// active Rust editor wherever it stands.

private const val NAME = "kaalang diagram"

private val ICON = IconLoader.getIcon("/icons/kaalang.svg", DiagramFile::class.java)

/** The type of the diagram's file, which gives its tab an icon and no text editor. */
private object DiagramFileType : FileType {
    override fun getName() = NAME

    override fun getDescription() = "The kaalang diagram of the flow or type at the cursor"

    override fun getDefaultExtension() = ""

    override fun getIcon() = ICON

    override fun isBinary() = true
}

/** What the diagram's tab opens: one per project. */
class DiagramFile : LightVirtualFile(NAME, DiagramFileType, "") {
    // What the diagram follows outlives its view: the IDE opens the tab in a new editor as it moves
    // it to another window.
    /** The editor the diagram follows. */
    var followed: Editor? = null
    /** The followed file, its document and the caret last read, which outlive a closed editor. */
    var latest: Triple<VirtualFile, Document, Int>? = null

    init {
        isWritable = false
    }
}

class DiagramEditorProvider : FileEditorProvider, DumbAware {
    override fun accept(project: Project, file: VirtualFile) = file is DiagramFile

    override fun createEditor(project: Project, file: VirtualFile): FileEditor =
        DiagramEditor(project, file as DiagramFile)

    override fun getEditorTypeId() = "kaalang-diagram"

    override fun getPolicy() = FileEditorPolicy.HIDE_DEFAULT_EDITOR
}

private class DiagramEditor(project: Project, private val file: DiagramFile) :
    UserDataHolderBase(), FileEditor {
    private val component: JComponent =
        if (JBCefApp.isSupported()) {
            DiagramView(project, this, file).component
        } else {
            JBLabel("Diagrams need JCEF, which this IDE does not provide.", SwingConstants.CENTER)
        }

    override fun getComponent() = component

    // A diagram that takes the focus would stop the editor's history there.
    override fun getPreferredFocusedComponent(): JComponent? = null

    override fun getName() = NAME

    override fun getFile() = file

    override fun setState(state: FileEditorState) {}

    override fun isModified() = false

    override fun isValid() = true

    override fun addPropertyChangeListener(listener: PropertyChangeListener) {}

    override fun removePropertyChangeListener(listener: PropertyChangeListener) {}

    override fun dispose() {}
}

/**
 * Opens the project's diagram to the right of the current editor, or brings the open one forward
 * where it stands; the focus stays in the code.
 */
fun showDiagram(project: Project) {
    val open = FileEditorManager.getInstance(project).openFiles.firstOrNull { it is DiagramFile }
    FileEditorManager.getInstance(project)
        .requestOpenFile(
            open ?: DiagramFile(),
            FileEditorOpenRequest.withFocus(false)
                .withOpenMode(FileEditorOpenMode.RIGHT_SPLIT)
                .withReuseOpen(true)
                .withSelectAsCurrent(false),
        )
}

/** Opens the project's diagram from a Rust editor of its sources, the files the diagram follows. */
class ShowDiagram : AnAction(), DumbAware {
    override fun getActionUpdateThread() = ActionUpdateThread.BGT

    override fun update(event: AnActionEvent) {
        val project = event.project
        val file = event.getData(CommonDataKeys.VIRTUAL_FILE)
        event.presentation.isEnabledAndVisible =
            project != null && file?.extension == "rs" && inSources(project, file)
    }

    override fun actionPerformed(event: AnActionEvent) {
        showDiagram(event.project ?: return)
    }
}

/**
 * A gutter icon at the name of each `#[kaa]` item of the sources that the crate's cfg set keeps,
 * which shows the item's diagram.
 */
class DiagramMarker : LineMarkerProvider, DumbAware {
    override fun getLineMarkerInfo(element: PsiElement): LineMarkerInfo<*>? {
        val item = element.parent
        if (
            item !is RsNameIdentifierOwner ||
                item !is RsOuterAttributeOwner ||
                item.nameIdentifier != element ||
                item.queryAttributes.metaItems.none { it.path?.referenceName == "kaa" } ||
                !item.isEnabledByCfg ||
                !inSources(item.project, item.containingFile?.virtualFile)
        ) {
            return null
        }
        return LineMarkerInfo(
            element,
            element.textRange,
            ICON,
            { "Show the diagram" },
            { _, name ->
                val file = name.containingFile?.virtualFile ?: return@LineMarkerInfo
                OpenFileDescriptor(name.project, file, name.textOffset).navigate(true)
                showDiagram(name.project)
            },
            GutterIconRenderer.Alignment.RIGHT,
            { "Show the diagram" },
        )
    }
}
