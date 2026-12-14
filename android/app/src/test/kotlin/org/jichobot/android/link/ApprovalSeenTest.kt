package org.jichobot.android.link

import org.junit.Assert.*
import org.junit.Test

class ApprovalSeenTest {
    @Test fun deduplicatesAndBoundsCache() {
        val seen = ApprovalSeen(2)
        assertTrue(seen.markIfNew("a")); assertFalse(seen.markIfNew("a"))
        assertTrue(seen.markIfNew("b")); assertTrue(seen.markIfNew("c"))
        assertTrue(seen.markIfNew("a")); assertFalse(seen.markIfNew(""))
    }
}
