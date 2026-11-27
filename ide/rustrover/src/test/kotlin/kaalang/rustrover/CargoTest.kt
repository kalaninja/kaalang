package kaalang.rustrover

import kotlin.test.Test
import kotlin.test.assertEquals

class CargoTest {
    @Test
    fun a_cfg_set_lists_names_values_and_enabled_features() {
        val text =
            cfgText(
                names = setOf("unix", "debug_assertions"),
                keyValues =
                    mapOf("target_os" to setOf("linux"), "target_feature" to setOf("sse", "sse2")),
                features = mapOf("default" to true, "gift" to false, "dep:serde" to true),
                test = false,
            )
        assertEquals(
            setOf(
                "debug_assertions",
                "unix",
                "target_os=\"linux\"",
                "target_feature=\"sse\"",
                "target_feature=\"sse2\"",
                "feature=\"default\"",
            ),
            text.lines().toSet(),
        )
    }

    @Test
    fun a_cfg_set_holds_test_when_rustrover_reads_it_as_true() {
        assertEquals("test", cfgText(emptySet(), emptyMap(), emptyMap(), test = true))
    }
}
