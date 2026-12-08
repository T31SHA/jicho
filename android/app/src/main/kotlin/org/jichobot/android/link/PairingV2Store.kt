package org.jichobot.android.link

/** Full enrollment state. Access information and K_dev are kept together in the encrypted store. */
data class EnrolledDevice(
    val deviceId: String, val desktopPublic: String, val relayUrl: String?, val room: String?,
    val accessInfo: String?, val kDev: ByteArray,
)

interface PairingV2Store {
    fun save(device: EnrolledDevice)
    fun load(): EnrolledDevice?
    fun clear()
}

/** Small deterministic fake for JVM tests; production storage is [AndroidPairingV2Store]. */
class InMemoryPairingV2Store : PairingV2Store {
    private var value: EnrolledDevice? = null
    override fun save(device: EnrolledDevice) { value = device.copy(kDev = device.kDev.copyOf()) }
    override fun load(): EnrolledDevice? = value?.copy(kDev = value!!.kDev.copyOf())
    override fun clear() { value = null }
}
