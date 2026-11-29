package kaalang.rustrover

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class EngineTest {
    @Test
    fun a_type_hint_reads_as_its_text() {
        assertEquals("Option<Hold>", typeText("Option&lt;Hold&gt;"))
    }

    @Test
    fun a_borrow_reads_as_the_type_it_refers_to() {
        assertEquals("i32", referent("&mut i32"))
        assertEquals("&Order", referent("&&Order"))
    }

    @Test
    fun a_receiver_reads_as_its_impl_type_behind_its_reference() {
        assertEquals("&Order", receiverType("&", "Order"))
        assertEquals("&mut Order", receiverType("&mut ", "Order"))
        assertEquals("Order", receiverType("mut ", "Order"))
    }

    @Test
    fun a_type_the_engine_has_not_inferred_gives_none() {
        assertNull(typeText("fn(&lt;unknown&gt;) -&gt; Money"))
    }
}
