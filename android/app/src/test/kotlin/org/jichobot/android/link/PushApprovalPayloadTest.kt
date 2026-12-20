package org.jichobot.android.link

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PushApprovalPayloadTest {
    @Test fun parsesOnlyMatchingUnexpiredApproval() {
        val json = """{"type":"approval.v2","approval_id":"a-1","expires_at":101,"agent":"Agent","tool":{"name":"shell","command":"npm test"}}"""
        val notice = PushApprovalPayload.parseApproval(json.toByteArray(), "a-1", 100)
        assertEquals(PushApprovalPayload.Notice("a-1", "Agent", "npm test"), notice)
        assertNull(PushApprovalPayload.parseApproval(json.toByteArray(), "other", 100))
        assertNull(PushApprovalPayload.parseApproval(json.toByteArray(), "a-1", 101))
    }

    @Test fun rejectsMalformedAndOutOfContractEnvelopes() {
        assertNull(PushApprovalPayload.parseEnvelope("not json".toByteArray()))
        assertNull(PushApprovalPayload.parseEnvelope("""{"t":"other","id":"a","c":"x"}""".toByteArray()))
        assertNull(PushApprovalPayload.parseEnvelope("""{"t":"approval.v2","id":"","c":"x"}""".toByteArray()))
        val valid = PushApprovalPayload.parseEnvelope("""{"t":"approval.v2","id":"a","c":"cipher"}""".toByteArray())
        assertEquals(PushApprovalPayload.Envelope("a", "cipher"), valid)
    }
}
