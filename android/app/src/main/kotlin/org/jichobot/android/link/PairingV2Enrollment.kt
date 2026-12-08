package org.jichobot.android.link

import java.security.KeyPair

/** Pure enrollment state machine. The transport owns v1 authentication; callers pass only messages from that connection. */
class PairingV2Enrollment(
    private val payload: PairingPayload,
    private val pPub: ByteArray,
    private val pLowPub: ByteArray,
    private val deviceName: String,
    private val store: PairingV2Store,
    private val clockSeconds: () -> Long = { System.currentTimeMillis() / 1000 },
    private val forgetV1Pairing: () -> Unit = {},
    /** Injectable for the vector test; production always uses a fresh key. */
    private val ephemeral: KeyPair = PairingV2Crypto.generateEphemeral(),
) {
    enum class State { WAITING, SAS, DONE, FAILED }
    data class Snapshot(val state: State, val sas: String? = null, val deviceId: String? = null, val error: String? = null)
    private val offer = requireNotNull(payload.v2)
    private val ePub = PairingV2Crypto.encodePoint(ephemeral.public)
    private var kDev: ByteArray? = null
    private var confirmed = false
    private var welcome = false
    private var deviceId: String? = null
    private var terminal = false
    var snapshot = Snapshot(State.WAITING)
        private set

    @Synchronized fun onV1Welcome(): String? {
        if (terminal || expired()) return fail("expired")
        snapshot = Snapshot(State.SAS, PairingV2Crypto.sas(offer.otp, offer.desktopPublic, pPub, pLowPub, ePub))
        return PairingV2Crypto.sealHello(offer.otp, pPub, pLowPub, ePub, deviceName, push = true)
    }

    @Synchronized fun codesMatch() { if (!terminal && snapshot.state == State.SAS) { confirmed = true; finishIfReady() } }

    @Synchronized fun onServerLine(line: String) {
        if (terminal) return
        try {
            val o = org.json.JSONObject(line)
            when (o.optString("type")) {
                "pair.abort.v2" -> fail("aborted")
                "pair.welcome.v2" -> {
                    if (expired() || welcome) { fail("invalid welcome"); return }
                    val id = o.getString("device_id")
                    val mac = java.util.Base64.getUrlDecoder().decode(o.getString("mac"))
                    val shared = PairingV2Crypto.ecdh(ephemeral.private, offer.ephemeralDesktopPublic)
                    val derived = PairingV2Crypto.kDev(shared, offer.otp)
                    if (!PairingV2Crypto.verifyWelcome(derived, id, pPub, mac)) { derived.fill(0); fail("invalid welcome"); return }
                    kDev = derived; deviceId = id; welcome = true; finishIfReady()
                }
            }
        } catch (_: Exception) { fail("invalid welcome") }
    }

    @Synchronized fun cancel() { fail("cancelled") }
    @Synchronized fun tick() { if (!terminal && expired()) fail("expired") }

    private fun expired() = clockSeconds() >= offer.expiresAt
    private fun finishIfReady() {
        if (confirmed && welcome && !terminal) {
            val secret = kDev ?: run { fail("missing secret"); return }
            store.save(EnrolledDevice(requireNotNull(deviceId), ApprovalsV2.base64Url(offer.desktopPublic), payload.relay?.url,
                payload.relay?.room, payload.relay?.access, secret.copyOf()))
            secret.fill(0); kDev = null; terminal = true
            snapshot = Snapshot(State.DONE, deviceId = deviceId)
        }
    }

    private fun fail(reason: String): String? {
        kDev?.fill(0); kDev = null
        // Nothing was stored by this attempt; an earlier enrollment is left alone.
        if (!terminal) { terminal = true; forgetV1Pairing(); snapshot = Snapshot(State.FAILED, error = reason) }
        return null
    }
}
