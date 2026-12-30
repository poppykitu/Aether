package app.aether.stream

import app.aether.stream.data.NetworkQualityProbe
import app.aether.stream.data.QualityPreset
import app.aether.stream.data.StreamScale
import org.junit.Assert.assertEquals
import org.junit.Test

class NetworkQualityProbeTest {
    @Test
    fun recommendsAppropriatePresetForEachLinkTier() {
        val excellent = NetworkQualityProbe.recommend(
            rttMs = 6, jitterMs = 2, lossPct = 0f, bwMbps = 150f, networkType = "Wi-Fi", isWifiOrLan = true
        )
        assertEquals(QualityPreset.HIGH, excellent.recommendedPreset)
        assertEquals(45, excellent.recommendedBitrateMbps)
        assertEquals(StreamScale.P100, excellent.recommendedScale)

        val balanced = NetworkQualityProbe.recommend(
            rttMs = 45, jitterMs = 10, lossPct = 1.0f, bwMbps = 30f, networkType = "Wi-Fi", isWifiOrLan = true
        )
        assertEquals(QualityPreset.BALANCED, balanced.recommendedPreset)
        assertEquals(20, balanced.recommendedBitrateMbps)
        assertEquals(StreamScale.P75, balanced.recommendedScale)

        val weak = NetworkQualityProbe.recommend(
            rttMs = 95, jitterMs = 24, lossPct = 3.2f, bwMbps = 10f, networkType = "Di động", isWifiOrLan = false
        )
        assertEquals(QualityPreset.LOW, weak.recommendedPreset)
        assertEquals(8, weak.recommendedBitrateMbps)
        assertEquals(StreamScale.P50, weak.recommendedScale)
    }
}
