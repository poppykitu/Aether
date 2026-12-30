package app.aether.stream

import app.aether.stream.data.AetherDefaults
import app.aether.stream.data.QrPairParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class QrPairParserTest {
    @Test
    fun parsesValidPairUri() {
        val raw = "aether://pair?signal=ws%3A%2F%2F10.0.0.5%3A8443%2Fws&stun=10.0.0.5%3A3478&token=qr_12345&host_id=win-1&host_name=MyPC"
        val res = QrPairParser.parse(raw)
        assertTrue(res.isSuccess)
        val p = res.getOrThrow()
        assertEquals("ws://10.0.0.5:8443/ws", p.signalUrl)
        assertEquals("10.0.0.5:3478", p.stunAddr)
        assertEquals("qr_12345", p.pairToken)
        assertEquals("win-1", p.hostId)
        assertEquals("MyPC", p.hostName)
    }

    @Test
    fun usesDefaultUrlsWhenOmitted() {
        val raw = "aether://pair?token=qr_abc"
        val p = QrPairParser.parse(raw).getOrThrow()
        assertEquals(AetherDefaults.SIGNAL_URL, p.signalUrl)
        assertEquals(AetherDefaults.STUN_ADDR, p.stunAddr)
        assertEquals("qr_abc", p.pairToken)
    }

    @Test
    fun rejectsInvalidSchemeOrMissingToken() {
        assertTrue(QrPairParser.parse("https://example.com").isFailure)
        assertTrue(QrPairParser.parse("aether://pair?host_id=win").isFailure)
    }
}
