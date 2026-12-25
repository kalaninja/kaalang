package kaalang.rustrover

import com.intellij.openapi.editor.colors.EditorColorsManager
import com.intellij.ui.ColorUtil
import com.intellij.ui.JBColor
import com.intellij.util.ui.JBUI
import com.intellij.util.ui.NamedColorUtil
import com.intellij.util.ui.UIUtil
import java.awt.Color

/** The IDE's colors and fonts as the `--vscode-*` variables `page.css` reads. */
fun themeCss(): String {
    val scheme = EditorColorsManager.getInstance().globalScheme
    val color: (String, Color) -> Color = JBColor::namedColor
    val variables =
        mapOf(
                "editor-background" to scheme.defaultBackground,
                "editor-foreground" to scheme.defaultForeground,
                "descriptionForeground" to UIUtil.getContextHelpForeground(),
                "errorForeground" to NamedColorUtil.getErrorForeground(),
                "textLink-foreground" to JBUI.CurrentTheme.Link.Foreground.ENABLED,
                "button-background" to color("Button.default.startBackground", JBColor.BLUE),
                "button-foreground" to color("Button.default.foreground", JBColor.WHITE),
                "button-border" to color("Button.startBorderColor", JBColor.border()),
                "button-secondaryBackground" to
                    color("Button.startBackground", scheme.defaultBackground),
                "button-secondaryForeground" to
                    color("Button.foreground", scheme.defaultForeground),
                "editorHoverWidget-background" to UIUtil.getToolTipBackground(),
                "editorHoverWidget-foreground" to UIUtil.getToolTipForeground(),
                "editorHoverWidget-border" to JBColor.border(),
            )
            .map { (name, value) -> "--vscode-$name: #${ColorUtil.toHex(value)};" }
    val font = UIUtil.getLabelFont()
    val fonts =
        listOf(
            "--vscode-font-family: '${font.family}', system-ui, sans-serif;",
            "--vscode-font-size: ${font.size}px;",
            "--vscode-editor-font-family: '${scheme.editorFontName}', monospace;",
        )
    return ":root {\n${(variables + fonts).joinToString("\n")}\n}\n"
}
