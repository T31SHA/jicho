package org.jichobot.android.link

import org.jichobot.android.core.SafeText
import org.json.JSONObject

/** Validates a sealed push envelope and extracts only the safe notification fields. */
object PushApprovalPayload {
    data class Envelope(val approvalId: String, val ciphertext: String)
    data class Notice(val approvalId: String, val agent: String, val command: String)

    fun parseEnvelope(bytes: ByteArray): Envelope? {
        return try {
            if (bytes.size > 4096) return null
            val body = JSONObject(String(bytes, Charsets.UTF_8))
            if (body.optString("t") != "approval.v2") return null
            val id = body.optString("id")
            val ciphertext = body.optString("c")
            if (id.length !in 1..64 || ciphertext.length !in 1..3000) return null
            Envelope(id, ciphertext)
        } catch (_: Exception) { null }
    }

    fun parseApproval(bytes: ByteArray, expectedId: String, nowSeconds: Long): Notice? {
        return try {
            val approval = JSONObject(String(bytes, Charsets.UTF_8))
            if (approval.optString("type") != "approval.v2" || approval.optString("approval_id") != expectedId) return null
            if (approval.optLong("expires_at", 0L) <= nowSeconds) return null
            val tool = approval.optJSONObject("tool") ?: return null
            val agent = SafeText.prose(approval.optString("agent")).take(80)
            val command = SafeText.prose(tool.optString("command").take(2048))
            Notice(expectedId, agent, command)
        } catch (_: Exception) { null }
    }
}
