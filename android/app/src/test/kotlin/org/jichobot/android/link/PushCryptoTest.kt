package org.jichobot.android.link

import java.io.File
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Assume
import org.junit.Test
import org.json.JSONObject

class PushCryptoTest {
    @Test fun opensRoundTripAndAuthenticatesApprovalId() {
        val secret = ByteArray(32) { it.toByte() }
        val nonce = ByteArray(12) { (it + 9).toByte() }
        val plain = "{\"type\":\"approval.v2\"}".toByteArray()
        val encrypted = Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.ENCRYPT_MODE, SecretKeySpec(PushCrypto.pushKey(secret), "AES"), GCMParameterSpec(128, nonce))
            updateAAD("approval-1".toByteArray()); doFinal(plain)
        }
        val envelope = Base64.getUrlEncoder().withoutPadding().encodeToString(nonce + encrypted)
        assertArrayEquals(plain, PushCrypto.open(envelope, "approval-1", secret))
        assertNull(PushCrypto.open(envelope, "another-id", secret))
    }

    /** The desktop's shared vector (windows/core/tests/vectors/push_v1.json, added by the m3-push-send slice). */
    @Test fun opensTheSharedDesktopVector() {
        val file = listOf(File("../windows/core/tests/vectors/push_v1.json"), File("../../windows/core/tests/vectors/push_v1.json"))
            .firstOrNull { it.isFile }
        Assume.assumeNotNull("push_v1.json is not in this checkout yet", file)
        val v = JSONObject(requireNotNull(file).readText())
        val hex = { s: String -> ByteArray(s.length / 2) { s.substring(it * 2, it * 2 + 2).toInt(16).toByte() } }
        val secret = hex(v.getString("device_secret_hex"))
        val opened = PushCrypto.open(v.getString("ciphertext_b64url"), v.getJSONObject("approval").getString("approval_id"), secret)
        assertArrayEquals(v.getString("plaintext_utf8").toByteArray(Charsets.UTF_8), opened)
    }
}
