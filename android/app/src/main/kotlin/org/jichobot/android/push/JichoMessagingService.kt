package org.jichobot.android.push

import com.google.firebase.messaging.FirebaseMessagingService
import org.jichobot.android.BuildConfig

/** FCM entry point. Delivery is intentionally fail-closed until v2 pairing storage supplies K_dev and relay metadata. */
class JichoMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        super.onNewToken(token)
        if (!BuildConfig.PUSH_ENABLED) return
        // Registration is driven by the v2 pairing lifecycle; this v1 Android store has no K_dev/device room binding yet.
    }

    override fun onMessageReceived(message: com.google.firebase.messaging.RemoteMessage) {
        if (!BuildConfig.PUSH_ENABLED) return
        // Do not display or act on ciphertext until the authenticated v2 device-secret and pending-approval stores exist.
    }
}
