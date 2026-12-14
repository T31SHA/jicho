package org.jichobot.android.link

import org.junit.Assert.assertEquals
import org.junit.Test

class ApprovalV2PolicyTest {
    @Test fun usesLowKeyOnlyForReadAndWrite() {
        assertEquals(ApprovalKeysV2.LOW, ApprovalV2Policy.keyAlias("read"))
        assertEquals(ApprovalKeysV2.LOW, ApprovalV2Policy.keyAlias("write"))
        listOf("exec", "network", "destructive", "secret").forEach {
            assertEquals(ApprovalKeysV2.STRONG, ApprovalV2Policy.keyAlias(it))
        }
    }
}
