package org.jichobot.android.link

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.spec.ECGenParameterSpec
import java.util.Base64

class DecisionV2FrameTest {
    @Test fun buildsVerifiableOnceDecision() {
        val pair = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
        val id = "a".repeat(32); val nonce = "b".repeat(32); val digest = "c".repeat(64)
        val signer = Signature.getInstance("SHA256withECDSA").apply { initSign(pair.private) }
        val frame = JSONObject(DecisionV2Frame.signed("approval", nonce, "allow", id, digest, signer))
        assertEquals("decision.v2", frame.getString("type")); assertEquals("once", frame.getString("scope"))
        val verifier = Signature.getInstance("SHA256withECDSA").apply { initVerify(pair.public) }
        verifier.update(ApprovalsV2.canonicalDecision("approval", "allow", id, digest, nonce, "once"))
        assertTrue(verifier.verify(Base64.getUrlDecoder().decode(frame.getString("sig"))))
    }
}
