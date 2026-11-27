package kaalang.rustrover

import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnAction
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.actionSystem.CommonDataKeys
import com.intellij.openapi.project.DumbAware
import com.intellij.openapi.project.Project
import com.intellij.openapi.wm.ToolWindow
import com.intellij.openapi.wm.ToolWindowFactory
import com.intellij.openapi.wm.ToolWindowManager
import com.intellij.ui.components.JBLabel
import com.intellij.ui.content.ContentFactory
import com.intellij.ui.jcef.JBCefApp
import javax.swing.SwingConstants

/** The tool window that shows the diagram of the flow or type at the cursor. */
class DiagramWindow : ToolWindowFactory, DumbAware {
    override fun createToolWindowContent(project: Project, toolWindow: ToolWindow) {
        val component =
            if (JBCefApp.isSupported()) {
                DiagramView(project, toolWindow.disposable).component
            } else {
                JBLabel(
                    "Diagrams need JCEF, which this IDE does not provide.",
                    SwingConstants.CENTER,
                )
            }
        toolWindow.contentManager.addContent(
            ContentFactory.getInstance().createContent(component, "", false),
        )
    }
}

/** Opens the diagram's tool window from a Rust editor. */
class ShowDiagram : AnAction(), DumbAware {
    override fun getActionUpdateThread() = ActionUpdateThread.BGT

    override fun update(event: AnActionEvent) {
        event.presentation.isEnabledAndVisible =
            event.project != null && event.getData(CommonDataKeys.VIRTUAL_FILE)?.extension == "rs"
    }

    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        ToolWindowManager.getInstance(project).getToolWindow("kaalang")?.show()
    }
}
