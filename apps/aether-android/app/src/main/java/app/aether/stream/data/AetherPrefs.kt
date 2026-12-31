package app.aether.stream.data

import android.content.Context
import android.content.SharedPreferences

class AetherPrefs(context: Context) {
    private val prefs: SharedPreferences =
        context.getSharedPreferences("aether_prefs", Context.MODE_PRIVATE)

    fun getAuthToken(): String = prefs.getString(KEY_AUTH_TOKEN, "")?.trim().orEmpty()

    fun getUserLabel(): String = prefs.getString(KEY_USER_LABEL, "")?.trim().orEmpty()

    fun isRememberSession(): Boolean = prefs.getBoolean(KEY_REMEMBER_SESSION, true)

    fun setRememberSession(remember: Boolean) {
        prefs.edit().putBoolean(KEY_REMEMBER_SESSION, remember).apply()
    }

    fun saveSession(token: String, userLabel: String) {
        prefs.edit()
            .putString(KEY_AUTH_TOKEN, token.trim())
            .putString(KEY_USER_LABEL, userLabel.trim())
            .apply()
    }

    fun clearSession() {
        prefs.edit()
            .remove(KEY_AUTH_TOKEN)
            .remove(KEY_USER_LABEL)
            .apply()
    }

    fun getCachedLanAddr(deviceId: String): String {
        val key = deviceId.trim()
        if (key.isEmpty()) return ""
        return prefs.getString(KEY_CACHED_LAN_PREFIX + key, "")?.trim().orEmpty()
    }

    fun setCachedLanAddr(deviceId: String, addr: String) {
        val key = deviceId.trim()
        val value = addr.trim()
        if (key.isEmpty() || value.isEmpty()) return
        prefs.edit().putString(KEY_CACHED_LAN_PREFIX + key, value).apply()
    }

    fun loadStreamConfig(): StreamConfig {
        val fpsIdx = prefs.getInt(KEY_FPS_IDX, 2)
        val fps = when (fpsIdx) {
            0 -> 60
            1 -> 90
            else -> 120
        }
        return StreamConfig(
            fps = fps,
            codecPref = CodecPref.fromIndex(prefs.getInt(KEY_CODEC_IDX, 0)),
            qualityPreset = QualityPreset.fromKey(prefs.getString(KEY_QUALITY_PRESET, "auto")),
            customBitrateMbps = prefs.getInt(KEY_CUSTOM_BITRATE_MBPS, 35).coerceIn(5, 120),
            useVdd = prefs.getBoolean(KEY_USE_VDD, true),
            targetDisplayIndex = prefs.getInt(KEY_TARGET_DISPLAY_INDEX, -1),
            privacyBlankMonitors = prefs.getBoolean(KEY_PRIVACY_BLANK_MONITORS, false),
            vddResolution = VddResolution.fromIndex(prefs.getInt(KEY_RES_IDX, 0)),
            vddScalePct = prefs.getInt(KEY_VDD_SCALE_PCT, 100).coerceIn(50, 100),
            streamScale = StreamScale.fromKey(prefs.getString(KEY_STREAM_SCALE, "auto")),
            showGamepad = prefs.getBoolean(KEY_SHOW_GAMEPAD, true),
            showHud = prefs.getBoolean(KEY_SHOW_HUD, false),
            hudShowFps = prefs.getBoolean(KEY_HUD_SHOW_FPS, true),
            hudShowNetMs = prefs.getBoolean(KEY_HUD_SHOW_NET_MS, true),
            hudShowVideoMs = prefs.getBoolean(KEY_HUD_SHOW_VIDEO_MS, true),
            hudShowLoss = prefs.getBoolean(KEY_HUD_SHOW_LOSS, true),
            hudShowBitrate = prefs.getBoolean(KEY_HUD_SHOW_BITRATE, false),
            hudShowJitter = prefs.getBoolean(KEY_HUD_SHOW_JITTER, false),
            hudShowCodec = prefs.getBoolean(KEY_HUD_SHOW_CODEC, true),
            hudShowMiniChart = prefs.getBoolean(KEY_HUD_SHOW_MINI_CHART, false),
            hudCollapsed = prefs.getBoolean(KEY_HUD_COLLAPSED, false),
            trackpadSensitivity = prefs.getFloat(KEY_TRACKPAD_SENSITIVITY, 1.2f).coerceIn(0.4f, 3.0f),
            trackpadLocalCursor = prefs.getBoolean(KEY_TRACKPAD_LOCAL_CURSOR, true),
            directIp = prefs.getString(KEY_DIRECT_IP, "")?.trim().orEmpty(),
            signalUrl = prefs.getString(KEY_SIGNAL_URL, AetherDefaults.SIGNAL_URL)
                ?.trim()
                ?.ifBlank { AetherDefaults.SIGNAL_URL }
                ?: AetherDefaults.SIGNAL_URL,
            stunAddr = prefs.getString(KEY_STUN_ADDR, AetherDefaults.STUN_ADDR)
                ?.trim()
                ?.ifBlank { AetherDefaults.STUN_ADDR }
                ?: AetherDefaults.STUN_ADDR
        )
    }

    fun saveStreamConfig(config: StreamConfig) {
        val fpsIdx = when (config.fps) {
            60 -> 0
            90 -> 1
            else -> 2
        }
        prefs.edit()
            .putInt(KEY_FPS_IDX, fpsIdx)
            .putInt(KEY_CODEC_IDX, config.codecPref.index)
            .putString(KEY_QUALITY_PRESET, config.qualityPreset.key)
            .putInt(KEY_CUSTOM_BITRATE_MBPS, config.customBitrateMbps.coerceIn(5, 120))
            .putBoolean(KEY_USE_VDD, config.useVdd)
            .putInt(KEY_TARGET_DISPLAY_INDEX, config.targetDisplayIndex)
            .putBoolean(KEY_PRIVACY_BLANK_MONITORS, config.privacyBlankMonitors)
            .putInt(KEY_RES_IDX, config.vddResolution.index)
            .putInt(KEY_VDD_SCALE_PCT, config.vddScalePct.coerceIn(50, 100))
            .putString(KEY_STREAM_SCALE, config.streamScale.key)
            .putBoolean(KEY_SHOW_GAMEPAD, config.showGamepad)
            .putBoolean(KEY_SHOW_HUD, config.showHud)
            .putBoolean(KEY_HUD_SHOW_FPS, config.hudShowFps)
            .putBoolean(KEY_HUD_SHOW_NET_MS, config.hudShowNetMs)
            .putBoolean(KEY_HUD_SHOW_VIDEO_MS, config.hudShowVideoMs)
            .putBoolean(KEY_HUD_SHOW_LOSS, config.hudShowLoss)
            .putBoolean(KEY_HUD_SHOW_BITRATE, config.hudShowBitrate)
            .putBoolean(KEY_HUD_SHOW_JITTER, config.hudShowJitter)
            .putBoolean(KEY_HUD_SHOW_CODEC, config.hudShowCodec)
            .putBoolean(KEY_HUD_SHOW_MINI_CHART, config.hudShowMiniChart)
            .putBoolean(KEY_HUD_COLLAPSED, config.hudCollapsed)
            .putFloat(KEY_TRACKPAD_SENSITIVITY, config.trackpadSensitivity.coerceIn(0.4f, 3.0f))
            .putBoolean(KEY_TRACKPAD_LOCAL_CURSOR, config.trackpadLocalCursor)
            .putString(KEY_DIRECT_IP, config.directIp.trim())
            .putString(KEY_SIGNAL_URL, config.signalUrl.trim().ifBlank { AetherDefaults.SIGNAL_URL })
            .putString(KEY_STUN_ADDR, config.stunAddr.trim().ifBlank { AetherDefaults.STUN_ADDR })
            .apply()
    }

    private companion object {
        const val KEY_AUTH_TOKEN = "google_token"
        const val KEY_CACHED_LAN_PREFIX = "cached_lan_addr_"
        const val KEY_USER_LABEL = "user_label"
        const val KEY_REMEMBER_SESSION = "remember_session"
        const val KEY_FPS_IDX = "fps_idx"
        const val KEY_CODEC_IDX = "codec_idx"
        const val KEY_QUALITY_PRESET = "quality_preset"
        const val KEY_CUSTOM_BITRATE_MBPS = "custom_bitrate_mbps"
        const val KEY_RES_IDX = "res_idx"
        const val KEY_VDD_SCALE_PCT = "vdd_scale_pct"
        const val KEY_STREAM_SCALE = "stream_scale"
        const val KEY_USE_VDD = "use_vdd"
        const val KEY_TARGET_DISPLAY_INDEX = "target_display_index"
        const val KEY_PRIVACY_BLANK_MONITORS = "privacy_blank_monitors"
        const val KEY_SHOW_GAMEPAD = "show_gamepad"
        const val KEY_SHOW_HUD = "show_hud"
        const val KEY_HUD_SHOW_FPS = "hud_show_fps"
        const val KEY_HUD_SHOW_NET_MS = "hud_show_net_ms"
        const val KEY_HUD_SHOW_VIDEO_MS = "hud_show_video_ms"
        const val KEY_HUD_SHOW_LOSS = "hud_show_loss"
        const val KEY_HUD_SHOW_BITRATE = "hud_show_bitrate"
        const val KEY_HUD_SHOW_JITTER = "hud_show_jitter"
        const val KEY_HUD_SHOW_CODEC = "hud_show_codec"
        const val KEY_HUD_SHOW_MINI_CHART = "hud_show_mini_chart"
        const val KEY_HUD_COLLAPSED = "hud_collapsed"
        const val KEY_TRACKPAD_SENSITIVITY = "trackpad_sensitivity"
        const val KEY_TRACKPAD_LOCAL_CURSOR = "trackpad_local_cursor"
        const val KEY_DIRECT_IP = "direct_ip"
        const val KEY_SIGNAL_URL = "signal_url"
        const val KEY_STUN_ADDR = "stun_addr"
    }
}
