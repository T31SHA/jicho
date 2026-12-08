package org.jichobot.android.link

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.MessageDigest
import java.security.PublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECParameterSpec
import java.security.spec.ECPoint
import java.security.spec.ECPublicKeySpec
import java.security.spec.ECPrivateKeySpec
import javax.crypto.Cipher
import javax.crypto.KeyAgreement
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** Wire cryptography for M3 pairing enrollment. This class has no Android dependencies. */
object PairingV2Crypto {
    private val utf8 = Charsets.UTF_8
    private val random = java.security.SecureRandom()

    fun helloKey(otp: ByteArray) = hkdf(otp, "jicho-pair".toByteArray(utf8), "jicho pair hello v1".toByteArray(utf8), 32)
    fun kDev(shared: ByteArray, otp: ByteArray) = hkdf(shared, otp, "jicho k_dev v1".toByteArray(utf8), 32)

    fun sas(otp: ByteArray, dPub: ByteArray, pPub: ByteArray, pLowPub: ByteArray, ePub: ByteArray): String {
        require(otp.size == 16 && (dPub.size == 32 || validPoint(dPub)) && listOf(pPub, pLowPub, ePub).all(::validPoint))
        val bytes = hkdf(otp + dPub + pPub + pLowPub + ePub, "jicho-pair-v2".toByteArray(utf8), "sas".toByteArray(utf8), 4)
        val n = ((bytes[0].toLong() and 255) shl 24) or ((bytes[1].toLong() and 255) shl 16) or
            ((bytes[2].toLong() and 255) shl 8) or (bytes[3].toLong() and 255)
        return (n % 1_000_000).toString().padStart(6, '0')
    }

    fun welcomeMac(kDev: ByteArray, deviceId: String, pPub: ByteArray): ByteArray {
        require(kDev.size == 32 && deviceId.length == 32 && deviceId.all { it in "0123456789abcdef" } && validPoint(pPub))
        return hmac(kDev, "jicho pair welcome v1".toByteArray(utf8) + deviceId.toByteArray(utf8) + pPub)
    }

    fun verifyWelcome(kDev: ByteArray, deviceId: String, pPub: ByteArray, mac: ByteArray): Boolean =
        runCatching { MessageDigest.isEqual(welcomeMac(kDev, deviceId, pPub), mac) }.getOrDefault(false)

    fun sealHello(otp: ByteArray, pPub: ByteArray, pLowPub: ByteArray, ePub: ByteArray, deviceName: String, push: Boolean): String {
        require(otp.size == 16 && listOf(pPub, pLowPub, ePub).all(::validPoint) && deviceName.length <= 64)
        val hello = org.json.JSONObject().put("p_pub", base64(pPub)).put("p_low_pub", base64(pLowPub))
            .put("e_pub", base64(ePub)).put("device_name", deviceName).put("platform", "android").put("push", push)
            .toString().toByteArray(utf8)
        val nonce = ByteArray(12).also(random::nextBytes)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.ENCRYPT_MODE, SecretKeySpec(helloKey(otp), "AES"), GCMParameterSpec(128, nonce))
            updateAAD("pair.hello.v2".toByteArray(utf8))
        }
        return org.json.JSONObject().put("type", "pair.hello.v2").put("sealed", base64(nonce + cipher.doFinal(hello))).toString()
    }

    fun generateEphemeral(): KeyPair = KeyPairGenerator.getInstance("EC").apply { initialize(ECGenParameterSpec("secp256r1")) }.generateKeyPair()
    fun encodePoint(key: PublicKey): ByteArray {
        val ec = key as java.security.interfaces.ECPublicKey
        return byteArrayOf(4) + fixed(ec.w.affineX) + fixed(ec.w.affineY)
    }
    fun decodePoint(point: ByteArray): PublicKey {
        require(validPoint(point))
        val params = ecParams()
        val w = ECPoint(BigInteger(1, point.copyOfRange(1, 33)), BigInteger(1, point.copyOfRange(33, 65)))
        return KeyFactory.getInstance("EC").generatePublic(ECPublicKeySpec(w, params))
    }
    fun ecdh(privateKey: java.security.PrivateKey, publicPoint: ByteArray): ByteArray =
        KeyAgreement.getInstance("ECDH").run { init(privateKey); doPhase(decodePoint(publicPoint), true); generateSecret().let { if (it.size == 32) it else ByteArray(32 - it.size) + it } }

    private fun validPoint(p: ByteArray) = p.size == 65 && p[0] == 4.toByte()
    private fun fixed(n: BigInteger): ByteArray = n.toByteArray().let { b -> if (b.size > 32) b.copyOfRange(b.size - 32, b.size) else ByteArray(32 - b.size) + b }
    private fun ecParams(): ECParameterSpec = java.security.AlgorithmParameters.getInstance("EC").run {
        init(ECGenParameterSpec("secp256r1")); getParameterSpec(ECParameterSpec::class.java)
    }
    private fun base64(b: ByteArray) = java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(b)
    private fun hmac(key: ByteArray, data: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(key, "HmacSHA256")); doFinal(data) }
    private fun hkdf(ikm: ByteArray, salt: ByteArray, info: ByteArray, length: Int): ByteArray {
        val prk = hmac(salt, ikm); var previous = ByteArray(0); val out = ByteArrayOutputStreamCompat()
        var i = 1
        while (out.size < length) { previous = hmac(prk, previous + info + byteArrayOf(i.toByte())); out.write(previous); i++ }
        return out.bytes().copyOf(length)
    }
    private class ByteArrayOutputStreamCompat { private val chunks = mutableListOf<ByteArray>(); var size = 0; private set; fun write(b: ByteArray) { chunks += b; size += b.size }; fun bytes() = chunks.fold(ByteArray(0)) { a, b -> a + b } }
}
