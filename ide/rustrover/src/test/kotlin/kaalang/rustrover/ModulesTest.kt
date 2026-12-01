package kaalang.rustrover

import com.fasterxml.jackson.databind.node.NullNode
import com.fasterxml.jackson.databind.node.TextNode
import kotlin.test.Test
import kotlin.test.assertEquals

class ModulesTest {
    @Test
    fun a_file_s_targets_are_read_again_only_after_its_text_or_cfg_changes() {
        var calls = 0
        lateinit var modules: Modules
        modules = Modules { job ->
            if (job["name"]?.asText() == "relationshipTargets") {
                calls += 1
                modules.answer(job["id"].asInt(), TextNode("[${job["args"][0].asText().length}]"))
            }
        }
        val first = modules.relationshipTargets("/a.rs", "text", "")
        modules.relationshipTargets("/a.rs", "text", "")
        val edited = modules.relationshipTargets("/a.rs", "edited", "")
        modules.relationshipTargets("/a.rs", "edited", "unix")
        assertEquals(listOf(listOf(4), listOf(6), 3), listOf(first, edited, calls))
    }

    @Test
    fun a_failed_reading_is_asked_again_and_forgetting_every_file_drops_the_rest() {
        var calls = 0
        var failing = true
        lateinit var modules: Modules
        modules = Modules { job ->
            if (job["name"]?.asText() == "relationshipTargets") {
                calls += 1
                val answer = if (failing) NullNode.instance else TextNode("[1]")
                modules.answer(job["id"].asInt(), answer)
            }
        }
        modules.relationshipTargets("/a.rs", "text", "")
        failing = false
        modules.relationshipTargets("/a.rs", "text", "")
        modules.relationshipTargets("/a.rs", "text", "")
        modules.forget(null)
        modules.relationshipTargets("/a.rs", "text", "")
        assertEquals(3, calls)
    }
}
