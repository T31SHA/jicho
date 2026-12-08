package org.jichobot.android.link

import org.junit.Assert.*
import org.junit.Assume
import org.junit.Test
import java.io.File

class ApprovalsV2Test {
    @Test fun pairingEnrollmentSharedVector() {
        val vector = org.json.JSONObject(File("src/test/resources/pairing_v2_enroll.json").readText())
        fun hex(name: String) = vector.getString(name).chunked(2).map { it.toInt(16).toByte() }.toByteArray()
        val otp = hex("otp")
        assertEquals(vector.getString("sas"), PairingV2Crypto.sas(otp, hex("d_pub"), hex("p_pub"), hex("p_low_pub"), hex("e_p_pub")))
        assertArrayEquals(hex("hello_key"), PairingV2Crypto.helloKey(otp))
        assertArrayEquals(hex("k_dev"), PairingV2Crypto.kDev(hex("shared"), otp))
        val params = java.security.AlgorithmParameters.getInstance("EC").apply { init(java.security.spec.ECGenParameterSpec("secp256r1")) }
            .getParameterSpec(java.security.spec.ECParameterSpec::class.java)
        val privateKey = java.security.KeyFactory.getInstance("EC").generatePrivate(java.security.spec.ECPrivateKeySpec(java.math.BigInteger(1, hex("e_p_priv")), params))
        assertArrayEquals(hex("shared"), PairingV2Crypto.ecdh(privateKey, hex("e_d_pub")))
        val mac = PairingV2Crypto.welcomeMac(hex("k_dev"), vector.getString("device_id"), hex("p_pub"))
        assertArrayEquals(hex("welcome_mac"), mac)
        assertTrue(PairingV2Crypto.verifyWelcome(hex("k_dev"), vector.getString("device_id"), hex("p_pub"), mac))
        assertFalse(PairingV2Crypto.verifyWelcome(hex("k_dev"), vector.getString("device_id"), hex("p_pub"), mac.copyOf().also { it[0] = (it[0].toInt() xor 1).toByte() }))
    }

    @Test fun pairingQrRequiresEphemeralDesktopPoint() {
        val point = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(65).also { it[0] = 4 })
        val otp = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(16))
        val qr = "jichobot://pair?v=1&host=localhost&port=1&fp=${"ab".repeat(32)}&token=abcdefghijklmnop&name=desk&pair=2&d=$point&e=$point&otp=$otp&exp=300"
        assertNotNull(ApprovalsV2.parsePairQr(qr, 1))
        assertNull(ApprovalsV2.parsePairQr(qr.replace("&e=$point", ""), 1))
    }
    @Test fun canonicalDecisionUsesSortedCompactEscapedJson() {
        val bytes = ApprovalsV2.canonicalDecision("a\"b", "allow", "phone\\id", "a".repeat(64), "b".repeat(32), "once")
        assertEquals("{\"approval_id\":\"a\\\"b\",\"decision\":\"allow\",\"device_id\":\"phone\\\\id\",\"input_digest\":\"${"a".repeat(64)}\",\"nonce\":\"${"b".repeat(32)}\",\"scope\":\"once\"}", String(bytes, Charsets.UTF_8))
    }

    @Test fun sasKnownAnswer() {
        val otp = ByteArray(16) { it.toByte() }
        val d = byteArrayOf(4) + ByteArray(64) { (it + 1).toByte() }
        val p = byteArrayOf(4) + ByteArray(64) { (it + 65).toByte() }
        assertEquals("906815", ApprovalsV2.sas(otp, d, p))
    }

    @Test fun approvalFrameIsStrict() {
        val valid = """{"type":"approval.v2","approval_id":"id","fingerprint":"compat","nonce":"${"a".repeat(32)}","agent":"Claude","session":{"id":"s","project":"p","branch":"main"},"tool":{"name":"Bash","command":"echo hi","input_digest":"${"b".repeat(64)}"},"risk":"exec","scopes":["once"],"created_at":1,"expires_at":2,"host":"desk"}"""
        assertEquals("Bash", requireNotNull(ApprovalsV2.parseApproval(valid)).toolName)
        assertNull(ApprovalsV2.parseApproval(valid.replace("exec", "unknown")))
        assertNull(ApprovalsV2.parseApproval(valid.replace("${"a".repeat(32)}", "bad")))
        assertEquals(ApprovalsV2.keyAlias("exec"), ApprovalsV2.keyAlias("secret"))
        assertEquals(ApprovalsV2.keyAlias("read"), ApprovalsV2.keyAlias("write"))
        assertNotEquals(ApprovalsV2.keyAlias("exec"), ApprovalsV2.keyAlias("read"))
    }

    @Test fun sharedDecisionVectorsWhenAvailable() {
        val file = listOf(File("../windows/core/tests/vectors/decision_v2.json"), File("../../windows/core/tests/vectors/decision_v2.json"))
            .firstOrNull { it.isFile } ?: File("../windows/core/tests/vectors/decision_v2.json")
        Assume.assumeTrue("Shared vector file absent; assumed to be added by the parallel Windows core change", file.isFile)
        // The vector schema is shared with Rust; keep this test useful without baking in a second vector copy.
        val root = org.json.JSONObject(file.readText())
        val vectors = root.optJSONArray("vectors") ?: root.optJSONArray("cases")
        Assume.assumeNotNull("Vector JSON has no vectors/cases array", vectors)
        for (i in 0 until requireNotNull(vectors).length()) {
            val row = vectors.getJSONObject(i)
            val d = row.getJSONObject("decision")
            val canonical = String(ApprovalsV2.canonicalDecision(d.getString("approval_id"), d.getString("decision"), d.getString("device_id"),
                d.getString("input_digest_hex"), d.getString("nonce_hex"), d.getString("scope")), Charsets.UTF_8)
            assertEquals(row.getString("canonical"), canonical)
            val point = hex(row.getString("public_key_hex"))
            val x = java.math.BigInteger(1, point.copyOfRange(1, 33)); val y = java.math.BigInteger(1, point.copyOfRange(33, 65))
            val params = java.security.AlgorithmParameters.getInstance("EC").apply { init(java.security.spec.ECGenParameterSpec("secp256r1")) }
                .getParameterSpec(java.security.spec.ECParameterSpec::class.java)
            val pub = java.security.KeyFactory.getInstance("EC").generatePublic(java.security.spec.ECPublicKeySpec(java.security.spec.ECPoint(x, y), params))
            val verifier = java.security.Signature.getInstance("SHA256withECDSA").apply { initVerify(pub); update(canonical.toByteArray(Charsets.UTF_8)) }
            assertEquals(row.getBoolean("expected_verify"), verifier.verify(hex(row.getString("signature_hex"))))
        }
    }

    private fun hex(s: String): ByteArray = s.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
}
