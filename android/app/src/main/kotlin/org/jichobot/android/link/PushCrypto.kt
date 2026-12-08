package org.jichobot.android.link

import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Android implementation of the shared M3 push envelope. */
object PushCrypto {
    private val salt = "jicho-push".toByteArray(Charsets.UTF_8)
    private val info = "jicho push v1".toByteArray(Charsets.UTF_8)

    fun pushKey(deviceSecret: ByteArray): ByteArray {
        require(deviceSecret.isNotEmpty())
        val prk = hmac(salt, deviceSecret)
        return hmac(prk, info + byteArrayOf(1)).copyOf(32)
    }

    /** Returns null on malformed input, authentication failure, or contract size violation. */
    fun open(ciphertext: String, approvalId: String, deviceSecret: ByteArray): ByteArray? = try {
        require(ciphertext.length in 1..3000 && approvalId.isNotEmpty() && approvalId.length <= 64)
        val packed = Base64.getUrlDecoder().decode(ciphertext)
        require(packed.size in 28..2250)
        val nonce = packed.copyOfRange(0, 12)
        val encrypted = packed.copyOfRange(12, packed.size)
        Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.DECRYPT_MODE, SecretKeySpec(pushKey(deviceSecret), "AES"), GCMParameterSpec(128, nonce))
            updateAAD(approvalId.toByteArray(Charsets.UTF_8))
            doFinal(encrypted)
        }
    } catch (_: Exception) { null }

    private fun hmac(key: ByteArray, data: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run {
        init(SecretKeySpec(key, "HmacSHA256")); doFinal(data)
    }
}
