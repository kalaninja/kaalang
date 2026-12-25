package kaalang.rustrover

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

class DiagramSettingsTest {
    @Test
    fun the_settings_offer_every_style_of_the_page_the_default_first() {
        val list =
            File("../page/styles.js").readText().substringAfter("STYLES = [").substringBefore("]")
        val styles = Regex("\"(\\w+)\"").findAll(list).map { it.groupValues[1] }.toList()
        assertEquals(styles, DiagramStyle.entries.map { it.name.lowercase() })
        assertEquals(DiagramStyle.entries.first(), DiagramSettings.Data().style)
    }
}
