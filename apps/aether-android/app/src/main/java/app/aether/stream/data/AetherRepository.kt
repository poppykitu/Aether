package app.aether.stream.data

import android.os.Build
import app.aether.stream.AetherNative
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

class AetherRepository {
    suspend fun discoverHosts(signalUrl: String, authToken: String): Result<List<HostDevice>> =
        withContext(Dispatchers.IO) {
            if (!AetherNative.isLoaded) {
                return@withContext Result.failure(
                    IllegalStateException("Thư viện native chưa sẵn sàng trên kiến trúc CPU này")
                )
            }
            runCatching {
                val raw = AetherNative.nativeDiscoverDevices(signalUrl, authToken).trim()
                if (raw.startsWith("[")) {
                    parseDevices(JSONArray(raw))
                } else {
                    val obj = JSONObject(raw)
                    if (!obj.optBoolean("ok", false)) {
                        throw IllegalStateException(obj.optString("error", "Không thể tải danh sách thiết bị"))
                    }
                    parseDevices(obj.optJSONArray("devices") ?: JSONArray())
                }
            }
        }

    suspend fun claimPairQr(payload: PairUriPayload): Result<PairClaimResult> =
        withContext(Dispatchers.IO) {
            if (!AetherNative.isLoaded) {
                return@withContext Result.failure(
                    IllegalStateException("Thư viện native chưa sẵn sàng trên kiến trúc CPU này")
                )
            }
            runCatching {
                val deviceName = "${Build.MANUFACTURER} ${Build.MODEL}".trim().ifBlank { "Aether-Android" }
                val deviceId = "android-${Build.MODEL.lowercase().replace(Regex("[^a-z0-9]+"), "-")}".take(32)
                val raw = AetherNative.nativeClaimPairQr(
                    signalWsUrl = payload.signalUrl,
                    pairToken = payload.pairToken,
                    deviceId = deviceId,
                    deviceName = deviceName
                )
                val obj = JSONObject(raw)
                if (!obj.optBoolean("ok", false)) {
                    throw IllegalStateException(obj.optString("error", "Không thể ghép nối mã QR"))
                }
                val devicesArr = obj.optJSONArray("devices") ?: JSONArray()
                PairClaimResult(
                    deviceToken = obj.getString("device_token"),
                    userSub = obj.optString("user_sub", ""),
                    hostDeviceId = obj.optString("host_device_id", ""),
                    devices = parseDevices(devicesArr)
                )
            }
        }

    suspend fun approveLoginQr(authToken: String, payload: LoginQrPayload): Result<String> =
        withContext(Dispatchers.IO) {
            if (!AetherNative.isLoaded) {
                return@withContext Result.failure(
                    IllegalStateException("Thư viện native chưa sẵn sàng trên kiến trúc CPU này")
                )
            }
            runCatching {
                val raw = AetherNative.nativeApproveLoginQr(
                    signalWsUrl = payload.signalUrl,
                    authToken = authToken,
                    loginToken = payload.loginToken
                )
                val obj = JSONObject(raw)
                if (!obj.optBoolean("ok", false)) {
                    throw IllegalStateException(obj.optString("error", "Không thể duyệt đăng nhập máy tính"))
                }
                obj.optString("device_name", payload.deviceName).ifBlank { payload.deviceName }
            }
        }

    private fun parseDevices(arr: JSONArray): List<HostDevice> {
        val list = mutableListOf<HostDevice>()
        for (i in 0 until arr.length()) {
            val obj = arr.optJSONObject(i) ?: continue
            if (!obj.optBoolean("is_host", false)) continue
            val id = obj.optString("device_id", "").trim()
            if (id.isEmpty()) continue
            list.add(
                HostDevice(
                    deviceId = id,
                    deviceName = obj.optString("device_name", id).ifBlank { id },
                    ownerSub = obj.optString("owner_sub", ""),
                    isHost = true
                )
            )
        }
        return list
    }
}
