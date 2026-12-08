package org.jichobot.android.link

import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URI
import org.json.JSONObject

/** Push registration uses the same relay base URL and ACCESS_KEY as room joins. Never logs request bodies. */
class PushRegistration(private val relayUrl: String, private val room: String, private val access: String, private val deviceId: String) {
    constructor(relay: RelayPairing, deviceId: String) : this(relay.url, relay.room, relay.access, deviceId)
    fun register(endpoint: String) {
        val parsed = try { URI(endpoint) } catch (_: Exception) { throw IOException("bad push endpoint") }
        if (endpoint.length !in 1..2048 || parsed.scheme != "https" || parsed.host.isNullOrBlank() || parsed.rawUserInfo != null || parsed.rawFragment != null) {
            throw IOException("bad push endpoint")
        }
        post("/push/register", JSONObject().put("room", room).put("device_id", deviceId)
            .put("platform", "android").put("endpoint", endpoint).toString(), 204)
    }

    fun unregister() = post("/push/unregister", JSONObject().put("room", room).put("device_id", deviceId).toString(), 204)

    private fun post(path: String, body: String, expected: Int) {
        require(deviceId.isNotBlank() && deviceId.length <= 64)
        val base = org.jichobot.android.link.RelayUrl.parse(relayUrl) ?: throw IOException("bad relay address")
        val httpBase = base.display.replaceFirst("wss://", "https://").replaceFirst("ws://", "http://")
        val connection = URL(httpBase.trimEnd('/') + path).openConnection() as HttpURLConnection
        try {
            connection.requestMethod = "POST"
            connection.instanceFollowRedirects = false
            connection.connectTimeout = 5_000
            connection.readTimeout = 5_000
            connection.doOutput = true
            connection.setRequestProperty("Authorization", "Bearer $access")
            connection.setRequestProperty("Content-Type", "application/json")
            connection.setFixedLengthStreamingMode(body.toByteArray(Charsets.UTF_8).size)
            connection.outputStream.use { it.write(body.toByteArray(Charsets.UTF_8)) }
            if (connection.responseCode != expected) throw IOException("push registration failed (${connection.responseCode})")
        } finally { connection.disconnect() }
    }
}
