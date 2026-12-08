package org.jichobot.android.link

import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import java.math.BigInteger
import java.nio.file.Files
import java.security.AlgorithmParameters
import java.security.KeyFactory
import java.security.spec.ECGenParameterSpec
import java.security.spec.ECPrivateKeySpec
import java.util.Base64

class PairingV2EnrollmentTest {
    private val vector = JSONObject(Files.readString(java.nio.file.Path.of("src/test/resources/pairing_v2_enroll.json")))
    private fun bytes(name: String) = hex(vector.getString(name))

    @Test fun reproducesSharedVectorIncludingJcaEcdhAndRejectsBadMac() {
        val otp = bytes("otp")
        val d = bytes("d_pub"); val ep = bytes("e_p_pub"); val p = bytes("p_pub"); val low = bytes("p_low_pub")
        assertEquals(vector.getString("sas"), PairingV2Crypto.sas(otp, d, p, low, ep))
        assertArrayEquals(bytes("hello_key"), PairingV2Crypto.helloKey(otp))
        assertArrayEquals(bytes("k_dev"), PairingV2Crypto.kDev(bytes("shared"), otp))
        val params = AlgorithmParameters.getInstance("EC").apply { init(ECGenParameterSpec("secp256r1")) }.getParameterSpec(java.security.spec.ECParameterSpec::class.java)
        val priv = KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(1, bytes("e_p_priv")), params))
        assertArrayEquals(bytes("shared"), PairingV2Crypto.ecdh(priv, bytes("e_d_pub")))
        assertArrayEquals(bytes("k_dev"), PairingV2Crypto.kDev(PairingV2Crypto.ecdh(priv, bytes("e_d_pub")), otp))
        val mac = PairingV2Crypto.welcomeMac(bytes("k_dev"), vector.getString("device_id"), p)
        assertArrayEquals(bytes("welcome_mac"), mac)
        assertTrue(PairingV2Crypto.verifyWelcome(bytes("k_dev"), vector.getString("device_id"), p, mac))
        mac[0] = (mac[0].toInt() xor 1).toByte()
        assertFalse(PairingV2Crypto.verifyWelcome(bytes("k_dev"), vector.getString("device_id"), p, mac))
    }

    @Test fun enrollmentPersistsOnlyAfterBothUserConfirmationAndValidWelcome() {
        val b64 = Base64.getUrlEncoder().withoutPadding()
        val link = "jichobot://pair?v=1&host=localhost&port=1&fp=${"ab".repeat(32)}&token=abcdefghijklmnop&name=desk&pair=2" +
            "&d=${b64.encodeToString(bytes("d_pub"))}&e=${b64.encodeToString(bytes("e_d_pub"))}&otp=${b64.encodeToString(bytes("otp"))}&exp=1300"
        val payload = PairingPayload.parse(link, 1000)!!
        val store = InMemoryPairingV2Store()
        val params = AlgorithmParameters.getInstance("EC").apply { init(ECGenParameterSpec("secp256r1")) }.getParameterSpec(java.security.spec.ECParameterSpec::class.java)
        val phoneEphemeral = java.security.KeyPair(PairingV2Crypto.decodePoint(bytes("e_p_pub")),
            KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(1, bytes("e_p_priv")), params)))
        val controller = PairingV2Enrollment(payload, bytes("p_pub"), bytes("p_low_pub"), "Phone", store, { 1000 }, {}, phoneEphemeral)
        controller.onV1Welcome()
        assertEquals("851133", controller.snapshot.sas)
        controller.codesMatch()
        assertNull(store.load())
        val priv = KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(1, bytes("e_d_priv")), params))
        val k = PairingV2Crypto.kDev(PairingV2Crypto.ecdh(priv, bytes("e_p_pub")), bytes("otp"))
        val mac = PairingV2Crypto.welcomeMac(k, vector.getString("device_id"), bytes("p_pub"))
        controller.onServerLine(JSONObject().put("type", "pair.welcome.v2").put("device_id", vector.getString("device_id"))
            .put("mac", b64.encodeToString(mac)).toString())
        assertEquals(PairingV2Enrollment.State.DONE, controller.snapshot.state)
        assertArrayEquals(k, store.load()!!.kDev)
    }

    private fun fixture(store: PairingV2Store, forgot: MutableList<String> = mutableListOf()): PairingV2Enrollment {
        val b64 = Base64.getUrlEncoder().withoutPadding()
        val link = "jichobot://pair?v=1&host=localhost&port=1&fp=${"ab".repeat(32)}&token=abcdefghijklmnop&name=desk&pair=2" +
            "&d=${b64.encodeToString(bytes("d_pub"))}&e=${b64.encodeToString(bytes("e_d_pub"))}&otp=${b64.encodeToString(bytes("otp"))}&exp=1300"
        val params = AlgorithmParameters.getInstance("EC").apply { init(ECGenParameterSpec("secp256r1")) }.getParameterSpec(java.security.spec.ECParameterSpec::class.java)
        val eph = java.security.KeyPair(PairingV2Crypto.decodePoint(bytes("e_p_pub")),
            KeyFactory.getInstance("EC").generatePrivate(ECPrivateKeySpec(BigInteger(1, bytes("e_p_priv")), params)))
        return PairingV2Enrollment(PairingPayload.parse(link, 1000)!!, bytes("p_pub"), bytes("p_low_pub"), "Phone", store, { 1000 }, { forgot += "v1" }, eph)
    }
    private fun welcome(mac: ByteArray = bytes("welcome_mac")) = JSONObject().put("type", "pair.welcome.v2")
        .put("device_id", vector.getString("device_id")).put("mac", Base64.getUrlEncoder().withoutPadding().encodeToString(mac)).toString()

    @Test fun welcomeBeforeTheMatchTapAlsoStoresOnlyAfterTheTap() {
        val store = InMemoryPairingV2Store(); val c = fixture(store); c.onV1Welcome()
        c.onServerLine(welcome()); assertNull(store.load())
        c.codesMatch(); assertEquals(PairingV2Enrollment.State.DONE, c.snapshot.state)
        assertArrayEquals(bytes("k_dev"), store.load()!!.kDev)
    }

    @Test fun badMacAbortAndCancelStoreNothingAndForgetTheV1Pairing() {
        for (case in 0..2) {
            val store = InMemoryPairingV2Store(); val forgot = mutableListOf<String>(); val c = fixture(store, forgot); c.onV1Welcome(); c.codesMatch()
            when (case) {
                0 -> c.onServerLine(welcome(ByteArray(32)))
                1 -> c.onServerLine("{\"type\":\"pair.abort.v2\"}")
                else -> c.cancel()
            }
            assertEquals(PairingV2Enrollment.State.FAILED, c.snapshot.state)
            assertNull(store.load()); assertEquals(listOf("v1"), forgot)
            c.onServerLine(welcome()); assertNull(store.load())
        }
    }

    @Test fun expiredOfferStoresNothing() {
        val store = InMemoryPairingV2Store(); var now = 1000L
        val b = fixture(store)
        val c = PairingV2Enrollment(PairingPayload.parse("jichobot://pair?v=1&host=localhost&port=1&fp=${"ab".repeat(32)}&token=abcdefghijklmnop&name=desk&pair=2&d=${Base64.getUrlEncoder().withoutPadding().encodeToString(bytes("d_pub"))}&e=${Base64.getUrlEncoder().withoutPadding().encodeToString(bytes("e_d_pub"))}&otp=${Base64.getUrlEncoder().withoutPadding().encodeToString(bytes("otp"))}&exp=1300", 1000)!!,
            bytes("p_pub"), bytes("p_low_pub"), "Phone", store, { now })
        c.onV1Welcome(); c.codesMatch(); now = 1300; c.onServerLine(welcome())
        assertEquals(PairingV2Enrollment.State.FAILED, c.snapshot.state); assertNull(store.load())
    }

    private fun hex(s: String) = s.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
}
