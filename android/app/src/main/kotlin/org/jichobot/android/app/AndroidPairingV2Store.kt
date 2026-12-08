package org.jichobot.android.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.jichobot.android.link.EnrolledDevice
import org.jichobot.android.link.PairingV2Store
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Stores enrollment metadata and K_dev in one AES-GCM blob protected by a non-exportable Keystore key. */
class AndroidPairingV2Store(context: Context) : PairingV2Store {
    private val appContext = context.applicationContext
    private val prefs = appContext.getSharedPreferences("jichobot_pairing_v2", Context.MODE_PRIVATE)
    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256).setUserAuthenticationRequired(false).build())
        }.generateKey()
    }
    @Synchronized override fun save(device: EnrolledDevice) {
        require(device.deviceId.matches(Regex("[0-9a-f]{32}")) && device.kDev.size == 32)
        val json = JSONObject().put("device_id", device.deviceId).put("desktop_public", device.desktopPublic)
            .put("relay_url", device.relayUrl).put("room", device.room).put("access_info", device.accessInfo)
            .put("k_dev", Base64.encodeToString(device.kDev, Base64.NO_WRAP))
        val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        val saved = prefs.edit().putString(PREF, Base64.encodeToString(cipher.iv + cipher.doFinal(json.toString().toByteArray(Charsets.UTF_8)), Base64.NO_WRAP)).commit()
        if (saved && device.relayUrl != null && device.room != null && device.accessInfo != null) {
            org.jichobot.android.push.JichoMessagingService.register(appContext)
        }
    }
    @Synchronized override fun load(): EnrolledDevice? = runCatching {
        val blob = Base64.decode(prefs.getString(PREF, null) ?: return null, Base64.NO_WRAP)
        require(blob.size > IV_SIZE)
        val plain = Cipher.getInstance("AES/GCM/NoPadding").run {
            init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, blob, 0, IV_SIZE)); doFinal(blob, IV_SIZE, blob.size - IV_SIZE)
        }
        val j = JSONObject(String(plain, Charsets.UTF_8))
        EnrolledDevice(j.getString("device_id"), j.getString("desktop_public"), j.optString("relay_url").ifEmpty { null },
            j.optString("room").ifEmpty { null }, j.optString("access_info").ifEmpty { null }, Base64.decode(j.getString("k_dev"), Base64.NO_WRAP))
    }.getOrNull()
    @Synchronized override fun clear() { prefs.edit().remove(PREF).commit() }
    private companion object { const val ALIAS = "jichobot_pairing_v2_store"; const val PREF = "enrollment"; const val IV_SIZE = 12 }
}
