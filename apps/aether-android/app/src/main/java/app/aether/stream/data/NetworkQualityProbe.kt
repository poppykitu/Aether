package app.aether.stream.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.net.InetSocketAddress
import java.net.Socket
import java.net.URI
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Measures real link RTT, jitter, packet loss, and Android NetworkCapabilities
 * to recommend an appropriate quality preset, bitrate ceiling (Mbps), and stream scale.
 */
object NetworkQualityProbe {
    suspend fun probe(context: Context, config: StreamConfig): NetworkProbeResult =
        withContext(Dispatchers.IO) {
            val (netType, bwMbps, isWifiOrLan) = inspectNetwork(context)
            val (host, port) = resolveTarget(config)

            val samples = mutableListOf<Int>()
            var failed = 0
            repeat(5) {
                val startNs = System.nanoTime()
                val ok = runCatching {
                    Socket().use { sock ->
                        sock.connect(InetSocketAddress(host, port), 1500)
                    }
                    true
                }.getOrDefault(false)
                if (ok) {
                    val ms = ((System.nanoTime() - startNs) / 1_000_000L).toInt().coerceAtLeast(1)
                    samples.add(ms)
                } else {
                    failed++
                }
                delay(55)
            }

            if (samples.isEmpty()) {
                return@withContext recommend(
                    rttMs = 140,
                    jitterMs = 35,
                    lossPct = 100f,
                    bwMbps = bwMbps.coerceAtMost(10f),
                    networkType = netType,
                    isWifiOrLan = isWifiOrLan
                )
            }

            val avgRtt = samples.average().roundToInt()
            val jitter = if (samples.size > 1) {
                var acc = 0
                for (i in 1 until samples.size) {
                    acc += abs(samples[i] - samples[i - 1])
                }
                (acc / (samples.size - 1)).coerceAtLeast(1)
            } else {
                1
            }
            val lossPct = (failed / 5f) * 100f
            recommend(avgRtt, jitter, lossPct, bwMbps, netType, isWifiOrLan)
        }

    fun recommend(
        rttMs: Int,
        jitterMs: Int,
        lossPct: Float,
        bwMbps: Float,
        networkType: String,
        isWifiOrLan: Boolean
    ): NetworkProbeResult {
        val cleanLoss = (lossPct.coerceIn(0f, 100f) * 10f).roundToInt() / 10f
        return when {
            cleanLoss >= 2.5f || rttMs > 75 || jitterMs > 18 || bwMbps < 14f -> NetworkProbeResult(
                rttMs = rttMs,
                jitterMs = jitterMs,
                lossPct = cleanLoss,
                networkType = networkType,
                grade = "Yếu",
                recommendedPreset = QualityPreset.LOW,
                recommendedBitrateMbps = 8,
                recommendedScale = StreamScale.P50,
                summary = "Đường truyền $networkType có độ trễ hoặc mất gói cao — ưu tiên Tiết kiệm (8 Mbps) và tỉ lệ 50%."
            )

            cleanLoss >= 0.8f || rttMs > 35 || jitterMs > 8 || bwMbps < 35f -> NetworkProbeResult(
                rttMs = rttMs,
                jitterMs = jitterMs,
                lossPct = cleanLoss,
                networkType = networkType,
                grade = "Trung bình",
                recommendedPreset = QualityPreset.BALANCED,
                recommendedBitrateMbps = 20,
                recommendedScale = StreamScale.P75,
                summary = "Đường truyền $networkType ổn định mức khá — phù hợp Cân bằng (20 Mbps) và tỉ lệ 75%."
            )

            isWifiOrLan && rttMs <= 16 && jitterMs <= 5 && cleanLoss < 0.2f && bwMbps >= 80f -> NetworkProbeResult(
                rttMs = rttMs,
                jitterMs = jitterMs,
                lossPct = cleanLoss,
                networkType = networkType,
                grade = "Xuất sắc",
                recommendedPreset = QualityPreset.HIGH,
                recommendedBitrateMbps = 45,
                recommendedScale = StreamScale.P100,
                summary = "Kết nối $networkType rất nhanh và ổn định — sẵn sàng Sắc nét (45 Mbps) ở tỉ lệ 100%."
            )

            else -> NetworkProbeResult(
                rttMs = rttMs,
                jitterMs = jitterMs,
                lossPct = cleanLoss,
                networkType = networkType,
                grade = "Tốt",
                recommendedPreset = QualityPreset.HIGH,
                recommendedBitrateMbps = 35,
                recommendedScale = StreamScale.P75,
                summary = "Đường truyền $networkType tốt — khuyến nghị Sắc nét (35–45 Mbps) và tỉ lệ 75%."
            )
        }
    }

    private fun inspectNetwork(context: Context): Triple<String, Float, Boolean> {
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            ?: return Triple("Mạng", 40f, true)
        val caps = cm.getNetworkCapabilities(cm.activeNetwork)
            ?: return Triple("Ngoại tuyến", 5f, false)
        val downMbps = (caps.linkDownstreamBandwidthKbps / 1000f).coerceAtLeast(5f)
        return when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) ->
                Triple("LAN", downMbps.coerceAtLeast(100f), true)
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ->
                Triple("Wi-Fi", downMbps, true)
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) ->
                Triple("Di động", downMbps.coerceAtMost(60f), false)
            else -> Triple("Mạng", downMbps, false)
        }
    }

    private fun resolveTarget(config: StreamConfig): Pair<String, Int> {
        val direct = config.directIp.trim()
        if (direct.isNotEmpty()) {
            return direct to 48000
        }
        return runCatching {
            val uri = URI(config.signalUrl)
            val host = uri.host ?: "bwfoyyxgiqpsdjkfniml.supabase.co"
            val port = if (uri.port > 0) uri.port else if (uri.scheme == "wss" || uri.scheme == "https") 443 else 80
            host to port
        }.getOrDefault("bwfoyyxgiqpsdjkfniml.supabase.co" to 443)
    }
}
