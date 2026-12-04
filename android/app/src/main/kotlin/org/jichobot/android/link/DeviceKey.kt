package org.jichobot.android.link

import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.security.spec.PKCS8EncodedKeySpec
import java.util.Base64

/**
 * This phone's P-256 key. The private key is PKCS#8 and is stored with the pairing,
 * encrypted by the Android Keystore. The public value is the uncompressed point
 * (0x04 || X || Y), base64url, which hello sends as `deviceKey`.
 */
/** Signs one decision with this phone's key. */
class DecisionSigner(val deviceId: String, val sign: (ByteArray) -> ByteArray)

object DeviceKey {
    data class Generated(val pkcs8: ByteArray, val publicPoint: String)

    /**
     * The bytes `jicho-core` verifies: compact JSON, keys in order, no spaces.
     * `scope` is always `once` on this phone.
     */
    fun canonical(approvalId: String, decision: String, deviceId: String, inputDigest: String, nonce: String): ByteArray {
        val json = buildString {
            append("{\"approval_id\":").append(quoted(approvalId))
            append(",\"decision\":").append(quoted(decision))
            append(",\"device_id\":").append(quoted(deviceId))
            append(",\"input_digest\":").append(quoted(inputDigest))
            append(",\"nonce\":").append(quoted(nonce))
            append(",\"scope\":\"once\"}")
        }
        return json.toByteArray(Charsets.UTF_8)
    }

    /** DER SHA-256 ECDSA, which is what the desktop's P-256 check accepts. */
    fun sign(pkcs8: ByteArray, message: ByteArray): ByteArray {
        val privateKey = KeyFactory.getInstance("EC").generatePrivate(PKCS8EncodedKeySpec(pkcs8))
        val signature = Signature.getInstance("SHA256withECDSA")
        signature.initSign(privateKey)
        signature.update(message)
        return signature.sign()
    }

    private fun quoted(value: String): String {
        val escaped = value.replace("\\", "\\\\").replace("\"", "\\\"")
        return "\"$escaped\""
    }

    fun generate(): Generated {
        val generator = KeyPairGenerator.getInstance("EC")
        generator.initialize(ECGenParameterSpec("secp256r1"))
        val pair = generator.generateKeyPair()
        val point = uncompressed(pair.public as ECPublicKey)
        return Generated(pair.private.encoded, base64Url(point))
    }

    fun base64Url(bytes: ByteArray): String =
        Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

    /** 65 bytes, or null when the text is not an uncompressed P-256 point. */
    fun decodePoint(text: String): ByteArray? {
        val raw = try {
            val padded = text + "=".repeat((4 - text.length % 4) % 4)
            Base64.getUrlDecoder().decode(padded)
        } catch (_: IllegalArgumentException) {
            return null
        }
        if (raw.size != 65 || raw[0] != 0x04.toByte()) return null
        return raw
    }

    private fun uncompressed(key: ECPublicKey): ByteArray {
        val x = coordinate(key.w.affineX)
        val y = coordinate(key.w.affineY)
        return byteArrayOf(0x04) + x + y
    }

    /** 32-byte unsigned big-endian coordinate. Java's toByteArray is signed. */
    private fun coordinate(value: BigInteger): ByteArray {
        val raw = value.toByteArray()
        val out = ByteArray(32)
        val start = if (raw.size > 32 && raw[0] == 0.toByte()) raw.size - 32 else 0
        val length = raw.size - start
        require(length in 1..32)
        System.arraycopy(raw, start, out, 32 - length, length)
        return out
    }
}
