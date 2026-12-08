package org.jichobot.android.link

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.net.URI
import java.security.KeyPairGenerator
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.util.Base64
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** Strict pure-JVM wire helpers for the v2 pairing and approval protocol. */
object ApprovalsV2 {
    private val encoder = Base64.getUrlEncoder().withoutPadding()
    private val decoder = Base64.getUrlDecoder()
    private val risks = setOf("read", "write", "exec", "network", "destructive", "secret")

    data class PairQr(val desktopPublic: ByteArray, val otp: ByteArray, val expiresAt: Long, val relay: String?, val room: String?)
    data class Approval(
        val approvalId: String, val fingerprint: String, val nonce: String, val agent: String,
        val sessionId: String, val project: String, val branch: String, val toolName: String,
        val command: String, val inputDigest: String, val risk: String, val scopes: List<String>,
        val createdAt: Long, val expiresAt: Long, val host: String,
    )

    fun parsePairQr(text: String, nowSeconds: Long): PairQr? {
        return try {
            val uri = URI(text.trim())
            if (uri.scheme != "jicho" || uri.host != "pair" || uri.rawFragment != null) return null
            val pairs = (uri.rawQuery ?: return null).split('&').map {
                val i = it.indexOf('='); require(i > 0); it.substring(0, i) to it.substring(i + 1)
            }
            val q = pairs.toMap(); require(q.size == pairs.size)
            require(q.keys.all { it in setOf("v", "d", "otp", "exp", "relay", "room") })
            require(q["v"] == "2")
            val d = decoder.decode(q.getValue("d")); val otp = decoder.decode(q.getValue("otp"))
            require(d.size == 65 && d[0] == 4.toByte() && otp.size == 16)
            val exp = q.getValue("exp").toLong(); require(nowSeconds < exp)
            require((q["relay"] == null) == (q["room"] == null))
            PairQr(d, otp, exp, q["relay"], q["room"])
        } catch (_: Exception) { null }
    }

    fun sas(otp: ByteArray, desktopPublic: ByteArray, phonePublic: ByteArray): String {
        require(otp.size == 16 && desktopPublic.size == 65 && phonePublic.size == 65)
        val salt = "jicho-pair-v2".toByteArray(Charsets.UTF_8)
        val prk = hmac(salt, otp + desktopPublic + phonePublic)
        val block = hmac(prk, "sas".toByteArray(Charsets.UTF_8) + byteArrayOf(1))
        val value = ((block[0].toLong() and 255) shl 24) or ((block[1].toLong() and 255) shl 16) or
            ((block[2].toLong() and 255) shl 8) or (block[3].toLong() and 255)
        return (value % 1_000_000).toString().padStart(6, '0')
    }

    fun hello(phonePublic: ByteArray, lowPublic: ByteArray, deviceName: String): String {
        require(phonePublic.size == 65 && phonePublic[0] == 4.toByte())
        require(lowPublic.size == 65 && lowPublic[0] == 4.toByte())
        val o = org.json.JSONObject()
        o.put("type", "pair.hello.v2").put("p_pub", base64Url(phonePublic)).put("p_low_pub", base64Url(lowPublic))
            .put("device_name", deviceName).put("platform", "android")
        return o.toString()
    }

    fun withdrawalApprovalId(json: String): String? {
        return try {
            val o = org.json.JSONObject(json)
            if (o.getString("type") != "approval.withdrawn") return null
            require(o.getString("reason") in setOf("resolved", "expired", "withdrawn"))
            o.getString("approval_id").takeIf { it.isNotBlank() }
        } catch (_: Exception) { null }
    }

    fun parseApproval(json: String): Approval? = try {
        val o = org.json.JSONObject(json)
        require(o.getString("type") == "approval.v2")
        val nonce = o.getString("nonce"); val digest = o.getJSONObject("tool").getString("input_digest")
        require(nonce.matches(Regex("[0-9a-f]{32}")) && digest.matches(Regex("[0-9a-f]{64}")))
        val risk = o.getString("risk"); require(risk in risks)
        val scopesJson = o.getJSONArray("scopes")
        val scopes = (0 until scopesJson.length()).map { scopesJson.getString(it) }
        require(scopes.isNotEmpty() && scopes.all { it == "once" || it == "session" })
        val session = o.getJSONObject("session"); val tool = o.getJSONObject("tool")
        val created = o.getLong("created_at"); val expires = o.getLong("expires_at"); require(expires > created)
        Approval(o.getString("approval_id"), o.getString("fingerprint"), nonce, o.getString("agent"),
            session.getString("id"), session.getString("project"), session.getString("branch"), tool.getString("name"),
            tool.getString("command"), digest, risk, scopes, created, expires, o.getString("host"))
    } catch (_: Exception) { null }

    fun canonicalDecision(approvalId: String, decision: String, deviceId: String, inputDigest: String, nonce: String, scope: String): ByteArray {
        require(decision == "allow" || decision == "deny")
        require(scope == "once" || scope == "session")
        require(inputDigest.matches(Regex("[0-9a-f]{64}")) && nonce.matches(Regex("[0-9a-f]{32}")))
        val fields = sortedMapOf("approval_id" to approvalId, "decision" to decision, "device_id" to deviceId,
            "input_digest" to inputDigest, "nonce" to nonce, "scope" to scope)
        return fields.entries.joinToString(prefix = "{", postfix = "}", separator = ",") { "${quote(it.key)}:${quote(it.value)}" }.toByteArray(Charsets.UTF_8)
    }

    fun keyAlias(risk: String): String = if (risk == "read" || risk == "write") "jicho.approval.v2.low" else "jicho.approval.v2.strong"
    fun base64Url(bytes: ByteArray): String = encoder.encodeToString(bytes)
    private fun quote(s: String): String = buildString {
        append('"'); s.forEach { c -> when (c) {
            '"' -> append("\\\""); '\\' -> append("\\\\"); '\b' -> append("\\b"); '\u000c' -> append("\\f")
            '\n' -> append("\\n"); '\r' -> append("\\r"); '\t' -> append("\\t")
            else -> if (c.code < 0x20) append("\\u%04x".format(c.code)) else append(c)
        } }; append('"')
    }
    private fun hmac(key: ByteArray, data: ByteArray): ByteArray = Mac.getInstance("HmacSHA256").run { init(SecretKeySpec(key, "HmacSHA256")); doFinal(data) }
}

/** Android Keystore keys used by v2. Private key bytes never leave the Keystore. */
object ApprovalKeysV2 {
    const val STRONG = "jicho.approval.v2.strong"
    const val LOW = "jicho.approval.v2.low"

    fun ensure(alias: String) {
        require(alias == STRONG || alias == LOW)
        val store = java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        if (store.containsAlias(alias)) return
        fun generate(strongBox: Boolean) {
            val low = alias == LOW
            val spec = KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN or KeyProperties.PURPOSE_VERIFY)
                .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256)
                .setUserAuthenticationRequired(true)
                .apply {
                    if (Build.VERSION.SDK_INT >= 30) setUserAuthenticationParameters(if (low) 300 else 0,
                        KeyProperties.AUTH_BIOMETRIC_STRONG or if (low) KeyProperties.AUTH_DEVICE_CREDENTIAL else 0)
                    else setUserAuthenticationValidityDurationSeconds(if (low) 300 else -1)
                    if (strongBox && Build.VERSION.SDK_INT >= 28) setIsStrongBoxBacked(true)
                }.build()
            KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").apply { initialize(spec) }.generateKeyPair()
        }
        try { if (Build.VERSION.SDK_INT >= 28 && android.os.Build.MANUFACTURER.isNotBlank()) generate(true) else generate(false) }
        catch (_: Exception) { generate(false) }
    }

    fun publicPoint(alias: String): ByteArray {
        ensure(alias)
        val store = java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val key = store.getCertificate(alias).publicKey as ECPublicKey
        fun coord(n: java.math.BigInteger): ByteArray {
            val b = n.toByteArray().let { if (it.size > 32) it.copyOfRange(it.size - 32, it.size) else it }
            return ByteArray(32 - b.size) + b
        }
        return byteArrayOf(4) + coord(key.w.affineX) + coord(key.w.affineY)
    }

    fun signature(alias: String): Signature {
        ensure(alias)
        return Signature.getInstance("SHA256withECDSA").apply {
            val store = java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            initSign(store.getKey(alias, null) as java.security.PrivateKey)
        }
    }
}
