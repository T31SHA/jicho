package org.jichobot.android.link

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeviceKeyTest {
    @Test fun aGeneratedPointIsAnUncompressedP256Point() {
        val first = DeviceKey.generate()
        val second = DeviceKey.generate()
        val point = DeviceKey.decodePoint(first.publicPoint)
        assertEquals(65, point!!.size)
        assertEquals(0x04.toByte(), point[0])
        assertNotEquals(first.publicPoint, second.publicPoint)
        assertTrue(first.pkcs8.isNotEmpty())
        assertNull(DeviceKey.decodePoint("not-a-key"))
    }
}

class DeviceHelloTest {
    @Test fun aHelloWithoutAKeyIsTheOldHello() {
        val o = JSONObject(Wire.encode(ClientMsg.Hello(1, "tok", "Pixel")))
        assertEquals(setOf("type", "v", "token", "device"), o.keys().asSequence().toSet())
    }

    @Test fun aHelloCarriesThePointOnlyWhenThereIsOne() {
        val point = DeviceKey.generate().publicPoint
        val o = JSONObject(Wire.encode(ClientMsg.Hello(1, "T".repeat(20), "Pixel", emptyList(), point)))
        assertEquals(point, o.getString("deviceKey"))
    }

    @Test fun aWelcomeKeepsADeviceCodeAndDropsAShortOne() {
        val token = "A".repeat(32)
        val welcome = Wire.decodeServer("""{"type":"welcome","v":1,"desktop":"PC","os":"windows","deviceToken":"$token"}""") as ServerMsg.Welcome
        assertEquals(token, welcome.deviceToken)
        val ignored = Wire.decodeServer("""{"type":"welcome","v":1,"desktop":"PC","os":"windows","deviceToken":"short"}""") as ServerMsg.Welcome
        assertNull(ignored.deviceToken)
        assertFalse(isDeviceToken("short"))
    }
}
