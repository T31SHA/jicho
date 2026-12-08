package org.jichobot.android.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.jichobot.android.link.DeviceKey
import org.jichobot.android.link.PairingPayload
import org.jichobot.android.link.PairingCodec
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps the pairing (which holds the secret token) encrypted with an AES-GCM key that never
 * leaves the Android Keystore. Backups are off (allowBackup=false), so it stays on this device.
 */
class SecureStore(context: Context) {
    private val prefs = context.getSharedPreferences("jichobot_link", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
        }.generateKey()
    }

    fun savePairing(p: PairingPayload) {
        // K and the relay's access key are inside the same Keystore-encrypted blob as the token: never in clear on the disk.
        val key = loadDeviceKey()
        write(PairingCodec.encode(p), key?.first, key?.second, loadDeviceId())
    }

    fun loadPairing(): PairingPayload? {
        val text = currentPairingText()
        if (text == null) {
            // A blob that will not decrypt is unusable. A blob that only holds the phone key is not a pairing.
            if (prefs.getString(PREF, null) != null && readPlain() == null) clearAll()
            return null
        }
        return PairingCodec.decode(text) ?: run {
            clearAll() // unreadable (key lost, corrupted): start clean instead of crashing
            null
        }
    }

    /** Drops the pairing. The phone's own key stays, so the same phone is recognized when it pairs again. */
    fun clearPairing() {
        val key = loadDeviceKey()
        if (key == null) clearAll() else write(null, key.first, key.second, loadDeviceId())
    }

    /** The phone's P-256 private key and its public point, in the same encrypted blob as the pairing. */
    fun saveDeviceKey(pkcs8: ByteArray, point: String) {
        if (DeviceKey.decodePoint(point) == null || pkcs8.isEmpty()) return
        write(currentPairingText(), pkcs8, point, loadDeviceId())
    }

    fun loadDeviceKey(): Pair<ByteArray, String>? {
        val plain = readPlain() ?: return null
        if (plain.startsWith("jichobot://")) return null
        return try {
            val o = JSONObject(plain)
            val pkcs8 = Base64.decode(o.optString("pkcs8", ""), Base64.NO_WRAP)
            val point = o.optString("point", "")
            if (pkcs8.isEmpty() || DeviceKey.decodePoint(point) == null) null else pkcs8 to point
        } catch (_: Exception) {
            null
        }
    }

    fun saveDeviceId(id: String) {
        if (id.isBlank()) return
        val key = loadDeviceKey()
        write(currentPairingText(), key?.first, key?.second, id)
    }

    fun loadDeviceId(): String? = currentDeviceId()

    /** The UnifiedPush endpoint lives inside the one encrypted blob, next to the pairing (RelayGuardsTest: one putString). */
    @Synchronized fun savePushEndpoint(endpoint: String?) {
        val o = blobObject()
        if (endpoint == null) o.remove("pushEndpoint")
        else if (endpoint.length <= 2048) o.put("pushEndpoint", endpoint)
        putBlob(o)
    }

    fun loadPushEndpoint(): String? = blobObject().optString("pushEndpoint", "").takeIf { it.isNotEmpty() && it.length <= 2048 }

    private fun putBlob(o: JSONObject) {
        prefs.edit().putString(PREF, encrypt(o.toString())).apply()
    }

    private fun blobObject(): JSONObject {
        val plain = readPlain() ?: return JSONObject().put("v", 2)
        if (plain.startsWith("jichobot://")) return JSONObject().put("v", 2).put("pairing", plain)
        return try { JSONObject(plain) } catch (_: Exception) { JSONObject().put("v", 2) }
    }

    /** One write for the whole blob, so the pairing and the phone key cannot end up in a second preference. */
    private fun write(pairing: String?, pkcs8: ByteArray?, point: String?, deviceId: String?) {
        val o = JSONObject()
        o.put("v", 2)
        if (!pairing.isNullOrEmpty()) o.put("pairing", pairing)
        if (pkcs8 != null && pkcs8.isNotEmpty()) o.put("pkcs8", Base64.encodeToString(pkcs8, Base64.NO_WRAP))
        if (!point.isNullOrEmpty()) o.put("point", point)
        if (!deviceId.isNullOrEmpty()) o.put("deviceId", deviceId)
        blobObject().optString("pushEndpoint", "").takeIf { it.isNotEmpty() }?.let { o.put("pushEndpoint", it) }
        putBlob(o)
    }

    private fun currentDeviceId(): String? {
        val plain = readPlain() ?: return null
        if (plain.startsWith("jichobot://")) return null
        return try {
            JSONObject(plain).optString("deviceId", "").ifEmpty { null }
        } catch (_: Exception) {
            null
        }
    }

    private fun currentPairingText(): String? {
        val plain = readPlain() ?: return null
        if (plain.startsWith("jichobot://")) return plain
        return try {
            JSONObject(plain).optString("pairing", "").ifEmpty { null }
        } catch (_: Exception) {
            null
        }
    }

    private fun readPlain(): String? {
        val blob = prefs.getString(PREF, null) ?: return null
        return try {
            decrypt(blob)
        } catch (_: Exception) {
            null
        }
    }

    private fun clearAll() {
        prefs.edit().remove(PREF).apply()
    }

    private fun encrypt(plain: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        val ct = c.doFinal(plain.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(c.iv + ct, Base64.NO_WRAP)
    }

    private fun decrypt(blob: String): String {
        val raw = Base64.decode(blob, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw, 0, IV_BYTES))
        }
        return String(c.doFinal(raw, IV_BYTES, raw.size - IV_BYTES), Charsets.UTF_8)
    }

    private companion object {
        const val ALIAS = "jichobot_pairing_key"
        const val PREF = "pairing"
        const val IV_BYTES = 12
    }
}
