package org.jichobot.android.core

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AuditChainTest {
    @Test
    fun aChainChecksOutUntilALineIsChanged() {
        val file = File.createTempFile("audit", ".jsonl")
        file.writeText("")
        val chain = AuditChain(file)
        assertTrue(chain.append("phone", "req-1", "allow", 1_000))
        assertTrue(chain.append("phone", "req-2", "always", 2_000))
        assertEquals(2, chain.verify())
        assertFalse(file.readText().contains("always"))
        assertFalse(chain.append("phone", "", "allow", 3))
        val broken = file.readText().replace("allow", "deny")
        assertNull(chain.verify(broken))
    }
}
