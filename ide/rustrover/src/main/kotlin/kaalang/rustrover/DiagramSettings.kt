package kaalang.rustrover

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.BaseState
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.SimplePersistentStateComponent
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.components.service
import com.intellij.openapi.options.BoundConfigurable
import com.intellij.openapi.ui.DialogPanel
import com.intellij.ui.dsl.builder.bindItem
import com.intellij.ui.dsl.builder.panel
import com.intellij.ui.dsl.builder.toNullableProperty
import com.intellij.ui.dsl.listCellRenderer.textListCellRenderer
import com.intellij.util.messages.Topic

/** The styles by the names the page knows them by, in lower case. */
enum class DiagramStyle(val title: String) {
    CARDS("Cards"),
    RAILS("Rails"),
    CLASSIC("Classic"),
    BLUEPRINT("Blueprint"),
}

/** Which of a style's colors a diagram is drawn in; `AUTO` suits the editor's theme. */
enum class DiagramTheme(val title: String) {
    AUTO("Same as the editor"),
    LIGHT("Light"),
    DARK("Dark"),
}

/** How the reader set diagrams to be drawn, in every project. */
@Service
@State(name = "kaalang.diagram", storages = [Storage("kaalang-diagram.xml")])
class DiagramSettings : SimplePersistentStateComponent<DiagramSettings.Data>(Data()) {
    class Data : BaseState() {
        var style by enum(DiagramStyle.CARDS)
        var theme by enum(DiagramTheme.AUTO)
    }

    fun interface Listener {
        fun changed()
    }

    companion object {
        @Topic.AppLevel val CHANGED = Topic(Listener::class.java)
    }
}

class DiagramConfigurable : BoundConfigurable("kaalang") {
    override fun createPanel(): DialogPanel {
        val state = service<DiagramSettings>().state
        return panel {
            row("Diagram style:") {
                comboBox(DiagramStyle.entries, textListCellRenderer { it?.title })
                    .bindItem(state::style.toNullableProperty())
            }
            row("Diagram theme:") {
                comboBox(DiagramTheme.entries, textListCellRenderer { it?.title })
                    .bindItem(state::theme.toNullableProperty())
            }
        }
    }

    override fun apply() {
        super.apply()
        ApplicationManager.getApplication()
            .messageBus
            .syncPublisher(DiagramSettings.CHANGED)
            .changed()
    }
}
