package org.jichobot.android.link

import org.json.JSONObject
import java.security.Signature

/** Pure frame builder. Signature is made by the caller only after biometric authentication. */
object DecisionV2Frame {
    fun signed(approvalId: String, nonce: String, decision: String, deviceId: String, inputDigest: String, signature: Signature): String {
        val canonical = ApprovalsV2.canonicalDecision(approvalId, decision, deviceId, inputDigest, nonce, "once")
        val sig = ApprovalsV2.base64Url(signature.run { update(canonical); sign() })
        return JSONObject().put("type", "decision.v2").put("approval_id", approvalId).put("nonce", nonce)
            .put("decision", decision).put("scope", "once").put("device_id", deviceId)
            .put("input_digest", inputDigest).put("sig", sig).toString()
    }
}
