package org.jichobot.android.push

import android.content.Context
import org.jichobot.android.app.SecureStore
import org.jichobot.android.app.AndroidPairingV2Store
import org.jichobot.android.app.Notifications
import org.jichobot.android.link.PushRegistration
import org.jichobot.android.link.PushCrypto
import org.jichobot.android.core.SafeText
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
        if (AndroidPairingV2Store(applicationContext).load() != null) performRegistration(applicationContext, endpoint.url)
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
        if (message.content.size > 4096) return
        if (!message.decrypted) return
        try {
            val body = JSONObject(String(message.content, Charsets.UTF_8))
            if (body.optString("t") != "approval.v2") return
            val id = body.optString("id")
            val ciphertext = body.optString("c")
            if (id.length !in 1..64 || ciphertext.length !in 1..3000) return
            val enrolled = AndroidPairingV2Store(applicationContext).load() ?: return
            val plain = PushCrypto.open(ciphertext, id, enrolled.kDev) ?: return
            val approval = JSONObject(String(plain, Charsets.UTF_8))
            if (approval.optString("type") != "approval.v2" || approval.optString("approval_id") != id) return
            if (approval.optLong("expires_at", 0L) <= System.currentTimeMillis() / 1000L) return
            val tool = approval.optJSONObject("tool") ?: return
            val agent = approval.optString("agent").take(80)
            val label = SafeText.requestLabel(tool.optString("name").take(64), tool.optString("command").take(2048))
            Notifications(applicationContext).showPushApproval(agent, label, id)
        } catch (_: Exception) {
            // Malformed messages are silently discarded.
        }
    }

    companion object {
        fun pushAvailable(context: Context): Boolean = UnifiedPush.getDistributors(context).isNotEmpty()

        fun register(context: Context) {
            if (!pushAvailable(context) || AndroidPairingV2Store(context).load() == null) return
            SecureStore(context).loadPushEndpoint()?.let { performRegistration(context, it) }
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
                    val enrolled = AndroidPairingV2Store(context).load() ?: return@Thread
                    val relayUrl = enrolled.relayUrl ?: return@Thread
                    val room = enrolled.room ?: return@Thread
                    val access = enrolled.accessInfo ?: return@Thread
                    PushRegistration(relayUrl, room, access, enrolled.deviceId).register(endpoint)
                } catch (_: Exception) {
                    // Do not expose capability endpoints or relay credentials in logs.
                }
            }.start()
        }

        private fun performUnregistration(context: Context) {
            val enrolled = AndroidPairingV2Store(context).load()
            val legacy = SecureStore(context).loadPairing()?.relay
            val legacyDeviceId = SecureStore(context).loadDeviceId()
            Thread {
                try {
                    if (enrolled != null && enrolled.relayUrl != null && enrolled.room != null && enrolled.accessInfo != null) {
                        PushRegistration(enrolled.relayUrl, enrolled.room, enrolled.accessInfo, enrolled.deviceId).unregister()
                    } else {
                        val pairing = legacy ?: return@Thread
                        val deviceId = legacyDeviceId ?: return@Thread
                        PushRegistration(pairing, deviceId).unregister()
                    }
                } catch (_: Exception) {
                    // Do not expose relay credentials in logs.
                }
            }.start()
        }
    }
}
