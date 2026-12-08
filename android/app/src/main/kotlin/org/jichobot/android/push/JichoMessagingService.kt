package org.jichobot.android.push

import android.content.Context
import org.jichobot.android.app.SecureStore
import org.jichobot.android.link.PushRegistration
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.INSTANCE_DEFAULT
import org.unifiedpush.android.connector.PushService
import org.unifiedpush.android.connector.UnifiedPush
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage
import org.json.JSONObject

/** UnifiedPush lifecycle. The relay endpoint is stored only inside Keystore-encrypted preferences. */
class JichoMessagingService : PushService() {
    override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
        if (instance != INSTANCE_DEFAULT || endpoint.url.length > 2048) return
        val store = SecureStore(applicationContext)
        store.savePushEndpoint(endpoint.url)
        performRegistration(applicationContext, endpoint.url)
    }

    override fun onUnregistered(instance: String) {
        if (instance != INSTANCE_DEFAULT) return
        val store = SecureStore(applicationContext)
        store.savePushEndpoint(null)
        performUnregistration(applicationContext)
    }

    override fun onRegistrationFailed(reason: FailedReason, instance: String) {
        // Deliberately do not log endpoint, distributor details, or registration data.
    }

    override fun onMessage(message: PushMessage, instance: String) {
        if (instance != INSTANCE_DEFAULT) return
        // Parse the small envelope defensively. Decryption/notification remains closed until the paired per-device
        // push secret and approval notification store are available in the Android enrollment flow.
        if (!message.decrypted) return
        try {
            val body = JSONObject(String(message.content, Charsets.UTF_8))
            if (body.optString("t") != "approval.v2") return
            val id = body.optString("id")
            val ciphertext = body.optString("c")
            if (id.length !in 1..64 || ciphertext.length !in 1..3000) return
            val store = SecureStore(applicationContext)
            if (store.loadPairing() == null || store.loadDeviceId().isNullOrBlank() || store.loadDeviceKey() == null) return
            // No plaintext is displayed or acted on without the enrollment secret required by PushCrypto.open.
        } catch (_: Exception) {
            // Malformed messages are silently discarded.
        }
    }

    companion object {
        fun pushAvailable(context: Context): Boolean = UnifiedPush.getDistributors(context).isNotEmpty()

        fun register(context: Context) {
            if (!pushAvailable(context)) return
            UnifiedPush.tryUseCurrentOrDefaultDistributor(context) { selected ->
                if (selected) UnifiedPush.register(context, messageForDistributor = "JichoBot approval notifications")
            }
        }

        fun unregister(context: Context) {
            UnifiedPush.unregister(context)
            performUnregistration(context)
            SecureStore(context).savePushEndpoint(null)
        }

        private fun performRegistration(context: Context, endpoint: String) {
            Thread {
                try {
                    val store = SecureStore(context)
                    val pairing = store.loadPairing()?.relay ?: return@Thread
                    val deviceId = store.loadDeviceId() ?: return@Thread
                    PushRegistration(pairing, deviceId).register(endpoint)
                } catch (_: Exception) {
                    // Do not expose capability endpoints or relay credentials in logs.
                }
            }.start()
        }

        private fun performUnregistration(context: Context) {
            Thread {
                try {
                    val store = SecureStore(context)
                    val pairing = store.loadPairing()?.relay ?: return@Thread
                    val deviceId = store.loadDeviceId() ?: return@Thread
                    PushRegistration(pairing, deviceId).unregister()
                } catch (_: Exception) {
                    // Do not expose relay credentials in logs.
                }
            }.start()
        }
    }
}
