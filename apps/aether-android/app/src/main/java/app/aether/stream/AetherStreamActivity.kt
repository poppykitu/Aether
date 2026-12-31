package app.aether.stream

import android.Manifest
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Color
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.AudioTrack
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.MediaRecorder
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.atomic.AtomicInteger
import android.util.Log
import android.view.Gravity
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.View
import android.view.Window
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.MicOff
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.PowerSettingsNew
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.ShowChart
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.SportsEsports
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.WifiOff
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color as ComposeColor
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.aether.stream.data.AetherPrefs
import app.aether.stream.data.CodecPref
import app.aether.stream.data.HostDisplayInfo
import app.aether.stream.data.QualityPreset
import app.aether.stream.data.StreamConfig
import app.aether.stream.data.StreamScale
import app.aether.stream.ui.components.M3ConnectedButtonGroup
import app.aether.stream.ui.components.M3ConnectedOption
import app.aether.stream.ui.components.M3ExpressiveLoadingIndicator
import app.aether.stream.ui.components.M3ExpressiveSwitch
import app.aether.stream.ui.components.M3LargeToggleButton
import app.aether.stream.ui.components.M3WavyLinearProgress
import app.aether.stream.ui.gamepad.XboxGamepadOverlay
import app.aether.stream.ui.theme.AetherColors
import app.aether.stream.ui.theme.AetherTheme
import kotlin.concurrent.thread
import kotlin.math.roundToInt

/**
 * Zero-copy native Android streaming viewport:
 * MediaCodec (KEY_LOW_LATENCY=1) -> SurfaceView + Radial VirtualGamepadView + Material 3 Expressive Compose overlays.
 */
class AetherStreamActivity : ComponentActivity(), SurfaceHolder.Callback, AetherNative.FrameCallback {
    private var codec: MediaCodec? = null
    private val prewarmLock = Any()
    private var prewarmedCodec: MediaCodec? = null
    private var prewarmedCodecId: Int = -1
    private var prewarmedWidth: Int = 0
    private var prewarmedHeight: Int = 0
    private var prewarmedSurface: Surface? = null
    private var prewarmGen: Long = 0L
    private var surface: Surface? = null
    private lateinit var rootLayout: FrameLayout
    private lateinit var surfaceView: SurfaceView
    private lateinit var gamepadView: VirtualGamepadView
    private lateinit var prefs: AetherPrefs
    private var vibrator: Vibrator? = null

    private val mainHandler = Handler(Looper.getMainLooper())
    private val decodeQueue = LinkedBlockingQueue<ByteArray>(4)
    @Volatile private var decodeRunning = false
    private var decodeThread: Thread? = null
    @Volatile private var outputRunning = false
    private var outputThread: Thread? = null
    private val audioQueue = LinkedBlockingQueue<ByteArray>(6)
    @Volatile private var audioRunning = false
    private var audioThread: Thread? = null
    @Volatile private var audioSampleRate = 48_000
    @Volatile private var micRunning = false
    private var micThread: Thread? = null
    private val micReqCode = 4001
    private val logLines = StringBuilder()
    private var sessionStarted = false
    @Volatile private var userDisconnected = false

    private val renderedFrames = AtomicInteger(0)
    private var firstInputLogged = false
    private var firstRenderLogged = false
    private var nullCodecLogged = false
    private var inputDropCount = 0

    // Instant single-press menu combo detector (Vol+ & Power or Vol+ & Vol-, no hold needed)
    private var volUpHeld = false
    private var volDownHeld = false
    private var powerHeld = false
    private var menuComboTriggered = false

    // Reactive Compose overlay state
    private var hostNameState by mutableStateOf("Máy tính Host")
    private var handshakeStage by mutableIntStateOf(0) // 0=connecting, 1=auth, 2=idr, 3=live
    private var gestureHintVisible by mutableStateOf(false)
    private var showHudState by mutableStateOf(false)
    private var showGamepadState by mutableStateOf(true)
    private var micEnabledState by mutableStateOf(false)
    private var touchScreenModeState by mutableStateOf(true)
    private var trackpadSensitivityState by mutableStateOf(1.2f)
    private var trackpadLocalCursorState by mutableStateOf(true)
    private var activeCodecLabel by mutableStateOf("Đang thương lượng")
    @Volatile private var activeCodecId = 1
    @Volatile private var dropUntilIdr = false
    @Volatile private var dropUntilIdrSinceMs = 0L
    private var liveFpsState by mutableIntStateOf(0)
    private var currentRttMs by mutableStateOf(-1f)
    private var currentVideoMs by mutableStateOf(-1f)
    private var currentJitterMs by mutableStateOf(0f)
    private var currentLossPct by mutableStateOf(0f)
    private var currentBitrateKbps by mutableIntStateOf(0)
    private var latencyHistory by mutableStateOf<List<Float>>(emptyList())
    private var videoLatencyHistory by mutableStateOf<List<Float>>(emptyList())
    private var lossHistory by mutableStateOf<List<Float>>(emptyList())
    private var hudShowFpsState by mutableStateOf(true)
    private var hudShowNetMsState by mutableStateOf(true)
    private var hudShowVideoMsState by mutableStateOf(true)
    private var hudShowLossState by mutableStateOf(true)
    private var hudShowBitrateState by mutableStateOf(false)
    private var hudShowJitterState by mutableStateOf(false)
    private var hudShowCodecState by mutableStateOf(true)
    private var hudShowMiniChartState by mutableStateOf(false)
    private var hudCollapsedState by mutableStateOf(false)
    private var quickMenuOpen by mutableStateOf(false)
    private var quickMenuLevel by mutableIntStateOf(0) // 0=main, 1=quick-settings, 2=advanced-metrics, 3=trackpad-settings
    private var quickMenuReturnLevel by mutableIntStateOf(0)
    private var logOverlayOpen by mutableStateOf(false)
    private var logTextState by mutableStateOf("Đang chờ phiên kết nối…")
    private var reconnectAttempt by mutableIntStateOf(0) // 0 = not reconnecting, 1..3 = active
    private var reconnectFailed by mutableStateOf(false)
    private var streamThread: Thread? = null
    private var applyingSettings by mutableStateOf(false)
    private var applyingSettingsLabel by mutableStateOf("")
    private var streamConfigState by mutableStateOf(StreamConfig())
    private var pendingStreamConfig by mutableStateOf<StreamConfig?>(null)
    private var hostDisplaysState by mutableStateOf<List<HostDisplayInfo>>(emptyList())
    private var activeDisplayIndexState by mutableIntStateOf(-1)
    private var hostVddAttachedState by mutableStateOf(false)
    private var hostMonitorsBlankedState by mutableStateOf(false)
    private var connectivityManager: ConnectivityManager? = null
    private var networkCallback: ConnectivityManager.NetworkCallback? = null
    @Volatile private var activeNetworkTag: String? = null
    @Volatile private var activeTransportMask: Int = 0
    private val networkSwitchHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private var pendingNetworkSwitchRunnable: Runnable? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

        prefs = AetherPrefs(this)
        startDecodeThread()
        vibrator = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            (getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager)?.defaultVibrator
        } else {
            @Suppress("DEPRECATION")
            getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
        }
        streamConfigState = prefs.loadStreamConfig()
        trackpadSensitivityState = streamConfigState.trackpadSensitivity
        trackpadLocalCursorState = streamConfigState.trackpadLocalCursor
        hudShowFpsState = streamConfigState.hudShowFps
        hudShowNetMsState = streamConfigState.hudShowNetMs
        hudShowVideoMsState = streamConfigState.hudShowVideoMs
        hudShowLossState = streamConfigState.hudShowLoss
        hudShowBitrateState = streamConfigState.hudShowBitrate
        hudShowJitterState = streamConfigState.hudShowJitter
        hudShowCodecState = streamConfigState.hudShowCodec
        hudShowMiniChartState = streamConfigState.hudShowMiniChart
        hudCollapsedState = streamConfigState.hudCollapsed
        hostNameState = intent.getStringExtra("host_name")?.takeIf { it.isNotBlank() }
            ?: intent.getStringExtra("target_id") ?: "Máy tính Host"
        showGamepadState = intent.getBooleanExtra("show_gamepad", streamConfigState.showGamepad)
        showHudState = intent.getBooleanExtra("show_hud", streamConfigState.showHud)

        rootLayout = FrameLayout(this).apply {
            setBackgroundColor(Color.parseColor("#050608"))
        }

        surfaceView = SurfaceView(this).apply {
            holder.addCallback(this@AetherStreamActivity)
            addOnLayoutChangeListener { _, left, top, right, bottom, _, _, _, _ ->
                val w = (right - left).toFloat()
                val h = (bottom - top).toFloat()
                if (w > 0f && h > 0f) {
                    gamepadView.setVideoBounds(left.toFloat(), top.toFloat(), w, h)
                }
            }
        }
        rootLayout.addView(
            surfaceView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
                Gravity.CENTER
            )
        )

        gamepadView = VirtualGamepadView(this).apply {
            // Controls are rendered by Compose XboxGamepadOverlay; keep VirtualGamepadView for touch/mouse
            showControls = false
            touchScreenMode = touchScreenModeState
            trackpadSensitivity = trackpadSensitivityState
            localCursorEnabled = trackpadLocalCursorState
            onTouchMouse = { dx, dy -> AetherNative.nativeSendMouseRel(dx, dy) }
            onTouchMouseAbs = { xn, yn -> AetherNative.nativeSendMouseAbs(xn, yn) }
            onTouchMouseBtn = { btn, pressed -> AetherNative.nativeSendMouseBtn(btn, pressed) }
            onTouchMouseWheel = { dx, dy -> AetherNative.nativeSendMouseWheel(dx, dy) }
            onTouchScreen = { pid, xn, yn, phase -> AetherNative.nativeSendTouch(pid, xn, yn, phase) }
        }
        rootLayout.addView(gamepadView)

        val composeOverlay = ComposeView(this).apply {
            setContent {
                AetherTheme {
                    StreamOverlayHost()
                }
            }
        }
        rootLayout.addView(
            composeOverlay,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT
            )
        )

        setContentView(rootLayout)
        enableImmersiveFullscreen()

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                when {
                    logOverlayOpen -> logOverlayOpen = false
                    quickMenuOpen && quickMenuLevel == 2 -> quickMenuLevel = quickMenuReturnLevel
                    quickMenuOpen && (quickMenuLevel == 1 || quickMenuLevel == 3) -> quickMenuLevel = 0
                    quickMenuOpen -> closeQuickMenuAndApplyPending()
                    else -> toggleQuickMenu()
                }
            }
        })

        registerNetworkSwitchCallback()
    }

    private fun transportMask(caps: NetworkCapabilities?): Int {
        if (caps == null) return 0
        var m = 0
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) m = m or 1
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)) m = m or 2
        if (caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)) m = m or 4
        return m
    }

    private fun triggerFastNetworkReconnect(reason: String) {
        if (!sessionStarted || userDisconnected || isFinishing || handshakeStage < 2) return
        pendingNetworkSwitchRunnable?.let { networkSwitchHandler.removeCallbacks(it) }
        val r = Runnable {
            if (!sessionStarted || userDisconnected || isFinishing || handshakeStage < 2) return@Runnable
            onLog("$reason; fast reconnecting...")
            reconnectAttempt = 1
            reconnectFailed = false
            renegotiateWithSettings(streamConfigState)
        }
        pendingNetworkSwitchRunnable = r
        networkSwitchHandler.postDelayed(r, 250L)
    }

    private fun registerNetworkSwitchCallback() {
        val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
        connectivityManager = cm
        val active = cm.activeNetwork
        activeNetworkTag = active?.toString()
        activeTransportMask = transportMask(active?.let { cm.getNetworkCapabilities(it) })
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                val newTag = network.toString()
                val prevTag = activeNetworkTag
                activeNetworkTag = newTag
                val newMask = transportMask(cm.getNetworkCapabilities(network))
                if (newMask != 0) activeTransportMask = newMask
                if (prevTag != null && prevTag != newTag) {
                    triggerFastNetworkReconnect("Network switched ($prevTag -> $newTag)")
                }
            }

            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                val newMask = transportMask(caps)
                val prevMask = activeTransportMask
                if (newMask != 0 && newMask != prevMask && prevMask != 0) {
                    activeNetworkTag = network.toString()
                    activeTransportMask = newMask
                    triggerFastNetworkReconnect("Network transport changed ($prevMask -> $newMask)")
                }
            }

            override fun onLost(network: Network) {
                val lostTag = network.toString()
                if (activeNetworkTag == lostTag) {
                    val next = cm.activeNetwork
                    val nextTag = next?.toString()
                    if (nextTag != null && nextTag != lostTag) {
                        activeNetworkTag = nextTag
                        activeTransportMask = transportMask(cm.getNetworkCapabilities(next))
                        triggerFastNetworkReconnect("Active network lost ($lostTag -> $nextTag)")
                    }
                }
            }
        }
        networkCallback = cb
        try {
            cm.registerDefaultNetworkCallback(cb)
        } catch (_: Throwable) {
        }
    }

    private fun isLanTransportActive(): Boolean {
        val cm = connectivityManager ?: return true
        val caps = cm.getNetworkCapabilities(cm.activeNetwork ?: return false) ?: return false
        return caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET)
    }

    private fun closeQuickMenuAndApplyPending() {
        val pending = pendingStreamConfig
        pendingStreamConfig = null
        quickMenuOpen = false
        quickMenuLevel = 0
        if (pending != null && pending != streamConfigState) {
            applyQuickSettingUpdate(
                pending.copy(
                    trackpadSensitivity = trackpadSensitivityState,
                    trackpadLocalCursor = trackpadLocalCursorState,
                    hudShowFps = hudShowFpsState,
                    hudShowNetMs = hudShowNetMsState,
                    hudShowVideoMs = hudShowVideoMsState,
                    hudShowLoss = hudShowLossState,
                    hudShowBitrate = hudShowBitrateState,
                    hudShowJitter = hudShowJitterState,
                    hudShowCodec = hudShowCodecState,
                    hudShowMiniChart = hudShowMiniChartState,
                    hudCollapsed = hudCollapsedState
                )
            )
        }
    }

    private fun toggleQuickMenu() {
        runOnUiThread {
            gestureHintVisible = false
            if (quickMenuOpen) {
                closeQuickMenuAndApplyPending()
            } else {
                pendingStreamConfig = null
                quickMenuLevel = 0
                quickMenuOpen = true
            }
        }
    }

    private fun copyLogsToClipboard() {
        val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("Aether Log", logLines.toString()))
        Toast.makeText(this, "Đã sao chép nhật ký", Toast.LENGTH_SHORT).show()
    }

    private fun applyQuickSettingUpdate(next: StreamConfig) {
        val prev = streamConfigState
        val needsRenegotiate = prev.fps != next.fps ||
            prev.codecPref != next.codecPref ||
            prev.streamScale != next.streamScale ||
            prev.vddScalePct != next.vddScalePct ||
            prev.vddResolution != next.vddResolution ||
            prev.useVdd != next.useVdd ||
            prev.privacyBlankMonitors != next.privacyBlankMonitors ||
            prev.qualityPreset != next.qualityPreset ||
            prev.customBitrateMbps != next.customBitrateMbps

        streamConfigState = next
        prefs.saveStreamConfig(next)

        if (!needsRenegotiate) {
            AetherNative.nativeRequestIdr()
            return
        }

        renegotiateWithSettings(next)
    }

    private fun renegotiateWithSettings(next: StreamConfig) {
        onLog("Applying quick settings: ${next.fps}fps, codec=${next.codecPref.label}, scale=${next.streamScale.label}")
        quickMenuOpen = false
        quickMenuLevel = 0
        applyingSettings = true
        applyingSettingsLabel = "Đang áp dụng ${next.fps} FPS · ${next.codecPref.label} · ${next.effectiveMaxBitrateKbps() / 1000} Mbps…"
        handshakeStage = 0
        reconnectAttempt = 0
        reconnectFailed = false

        runOnUiThread { applyDisplayRefreshRate(next.fps) }

        val prevThread = streamThread
        thread(name = "aether-renegotiate") {
            userDisconnected = true
            AetherNative.nativeStopSession()
            try {
                prevThread?.join(1500L)
            } catch (_: InterruptedException) {
            }
            decodeQueue.clear()
            stopOutputThread()
        stopAudioThread()
            runOnUiThread {
                if (isFinishing || surface?.isValid != true) return@runOnUiThread
                try {
                    codec?.stop()
                    codec?.release()
                } catch (_: Throwable) {
                }
                codec = null
                userDisconnected = false
                sessionStarted = false
                startSessionLoop()
            }
        }
    }

    @Composable
    private fun StreamOverlayHost() {
        Box(modifier = Modifier.fillMaxSize()) {
            // 0. Compose Xbox Gamepad Overlay (renders when enabled & stream is live)
            if (showGamepadState && handshakeStage >= 3) {
                XboxGamepadOverlay(
                    onStateChange = { gp ->
                        AetherNative.nativeSendGamepad(
                            gp.buttonBitmask,
                            gp.leftTriggerByte.toInt(),
                            gp.rightTriggerByte.toInt(),
                            gp.leftStick.toShortX().toInt(),
                            gp.leftStick.toShortY().toInt(),
                            gp.rightStick.toShortX().toInt(),
                            gp.rightStick.toShortY().toInt()
                        )
                    }
                )
            }

            // 1. Top-left customizable HUD overlay with collapse toggle & optional mini chart
            AnimatedVisibility(
                visible = showHudState && handshakeStage >= 3 && !quickMenuOpen,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier
                    .align(Alignment.TopStart)
                    .padding(start = 16.dp, top = 12.dp)
            ) {
                StreamMetricsOverlay()
            }

            // 2. Transient 3.2s gesture hint after un-blur reveal
            AnimatedVisibility(
                visible = gestureHintVisible && !quickMenuOpen,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 14.dp)
            ) {
                Surface(
                    shape = CircleShape,
                    color = ComposeColor(0xE0181C27),
                    border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.1f))
                ) {
                    Text(
                        text = "Vuốt quay lại để mở menu",
                        color = AetherColors.TextPrimary,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)
                    )
                }
            }

            // 3. 3-Stage Handshake & Un-Blur Reveal Overlay
            AnimatedVisibility(
                visible = handshakeStage < 3 && !reconnectFailed && reconnectAttempt == 0,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier.fillMaxSize()
            ) {
                val (stageLabel, stageProgress) = if (applyingSettings) {
                    val msg = when (handshakeStage) {
                        0 -> applyingSettingsLabel.ifBlank { "Đang áp dụng cài đặt mới…" }
                        1 -> "Đang thống nhất codec & độ phân giải với máy tính…"
                        else -> "Đang nhận khung hình mới…"
                    }
                    msg to when (handshakeStage) {
                        0 -> 0.30f
                        1 -> 0.68f
                        else -> 0.94f
                    }
                } else {
                    when (handshakeStage) {
                        0 -> "Đang tìm đường kết nối…" to 0.28f
                        1 -> "Đang xác thực an toàn với máy tính…" to 0.65f
                        else -> "Đang nhận khung hình đầu tiên…" to 0.94f
                    }
                }
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(ComposeColor(0xEB0B0D14)),
                    contentAlignment = Alignment.Center
                ) {
                    Column(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(14.dp)
                    ) {
                        M3ExpressiveLoadingIndicator(size = 64.dp)
                        Text(
                            text = hostNameState,
                            color = AetherColors.TextPrimary,
                            fontSize = 17.sp,
                            fontWeight = FontWeight.Bold
                        )
                        Text(
                            text = stageLabel,
                            color = AetherColors.TextSecondary,
                            fontSize = 12.5.sp
                        )
                        M3WavyLinearProgress(progress = stageProgress)
                        Spacer(Modifier.height(4.dp))
                        Surface(
                            onClick = {
                                userDisconnected = true
                                finish()
                            },
                            shape = CircleShape,
                            color = AetherColors.SurfaceContainerHighest
                        ) {
                            Text(
                                text = "Hủy",
                                color = AetherColors.TextPrimary,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.padding(horizontal = 24.dp, vertical = 10.dp)
                            )
                        }
                    }
                }
            }

            // 4. Auto-Reconnect Overlay (3 attempts: 2s -> 4s -> 6s)
            AnimatedVisibility(
                visible = reconnectAttempt in 1..3 && !reconnectFailed,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier.fillMaxSize()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(ComposeColor(0xCC0A0C12)),
                    contentAlignment = Alignment.Center
                ) {
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        color = ComposeColor(0xFF1A1E2B),
                        border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
                        modifier = Modifier.widthIn(max = 360.dp)
                    ) {
                        Column(
                            modifier = Modifier.padding(22.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(12.dp)
                        ) {
                            M3ExpressiveLoadingIndicator(size = 48.dp)
                            Text(
                                text = "Đang kết nối lại ($reconnectAttempt/3)…",
                                color = AetherColors.TextPrimary,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Bold
                            )
                            Text(
                                text = "Giữ nguyên phiên làm việc và chờ máy tính phản hồi",
                                color = AetherColors.TextSecondary,
                                fontSize = 12.sp
                            )
                            Surface(
                                onClick = {
                                    userDisconnected = true
                                    finish()
                                },
                                shape = CircleShape,
                                color = AetherColors.ErrorContainer
                            ) {
                                Text(
                                    text = "Ngắt kết nối",
                                    color = AetherColors.Error,
                                    fontSize = 12.5.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp)
                                )
                            }
                        }
                    }
                }
            }

            // 5. Compact 3-Button Reconnect Failed Dialog (never auto-expands raw logs)
            AnimatedVisibility(
                visible = reconnectFailed && !logOverlayOpen,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier.fillMaxSize()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(ComposeColor(0xD90A0C12)),
                    contentAlignment = Alignment.Center
                ) {
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        color = ComposeColor(0xFF1A1E2B),
                        border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
                        modifier = Modifier
                            .padding(20.dp)
                            .widthIn(max = 400.dp)
                    ) {
                        Column(
                            modifier = Modifier.padding(22.dp),
                            verticalArrangement = Arrangement.spacedBy(14.dp),
                            horizontalAlignment = Alignment.CenterHorizontally
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.WifiOff,
                                contentDescription = null,
                                tint = AetherColors.Error,
                                modifier = Modifier.size(32.dp)
                            )
                            Text(
                                text = "Không thể khôi phục kết nối",
                                color = AetherColors.TextPrimary,
                                fontSize = 16.sp,
                                fontWeight = FontWeight.Bold
                            )
                            Text(
                                text = "Đã thử kết nối lại 3 lần tới $hostNameState nhưng không nhận được phản hồi.",
                                color = AetherColors.TextSecondary,
                                fontSize = 12.sp
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp)
                            ) {
                                Surface(
                                    onClick = { copyLogsToClipboard() },
                                    shape = RoundedCornerShape(16.dp),
                                    color = AetherColors.SurfaceContainerHighest,
                                    modifier = Modifier.weight(1f)
                                ) {
                                    Row(
                                        modifier = Modifier.padding(vertical = 11.dp),
                                        horizontalArrangement = Arrangement.Center,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Icon(Icons.Rounded.ContentCopy, null, tint = AetherColors.TextPrimary, modifier = Modifier.size(15.dp))
                                        Spacer(Modifier.width(5.dp))
                                        Text("Sao chép log", color = AetherColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                                Surface(
                                    onClick = {
                                        reconnectFailed = false
                                        reconnectAttempt = 0
                                        handshakeStage = 0
                                        sessionStarted = false
                                        surface?.let { startSessionLoop() }
                                    },
                                    shape = CircleShape,
                                    color = AetherColors.Primary,
                                    modifier = Modifier.weight(1f)
                                ) {
                                    Row(
                                        modifier = Modifier.padding(vertical = 11.dp),
                                        horizontalArrangement = Arrangement.Center,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Icon(Icons.Rounded.Refresh, null, tint = AetherColors.OnPrimary, modifier = Modifier.size(15.dp))
                                        Spacer(Modifier.width(5.dp))
                                        Text("Thử lại", color = AetherColors.OnPrimary, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                                    }
                                }
                                Surface(
                                    onClick = {
                                        userDisconnected = true
                                        finish()
                                    },
                                    shape = RoundedCornerShape(16.dp),
                                    color = AetherColors.ErrorContainer,
                                    modifier = Modifier.weight(1f)
                                ) {
                                    Box(
                                        modifier = Modifier.padding(vertical = 11.dp),
                                        contentAlignment = Alignment.Center
                                    ) {
                                        Text("Ngắt kết nối", color = AetherColors.Error, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 6. 2-Level Material 3 Expressive Quick Menu
            AnimatedVisibility(
                visible = quickMenuOpen,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier.fillMaxSize()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(ComposeColor(0xB307080D))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null
                        ) { closeQuickMenuAndApplyPending() },
                    contentAlignment = Alignment.Center
                ) {
                    Surface(
                        shape = RoundedCornerShape(28.dp),
                        color = ComposeColor(0xFF1A1E2B),
                        border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.09f)),
                        modifier = Modifier
                            .padding(16.dp)
                            .widthIn(max = 430.dp)
                            .fillMaxWidth()
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null
                            ) {}
                    ) {
                        AnimatedContent(
                            targetState = quickMenuLevel,
                            transitionSpec = { fadeIn() togetherWith fadeOut() },
                            label = "quick_menu_level"
                        ) { level ->
                            when (level) {
                                0 -> QuickMenuMainLevel()
                                1 -> QuickMenuSettingsLevel()
                                2 -> QuickMenuAdvancedMetricsLevel()
                                else -> QuickMenuTrackpadSettingsLevel()
                            }
                        }
                    }
                }
            }

            // 7. Manual Log Viewer Overlay
            AnimatedVisibility(
                visible = logOverlayOpen,
                enter = fadeIn(),
                exit = fadeOut(),
                modifier = Modifier.fillMaxSize()
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(ComposeColor(0xCC07080D))
                        .padding(20.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Surface(
                        shape = RoundedCornerShape(24.dp),
                        color = ComposeColor(0xFF141720),
                        border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.09f)),
                        modifier = Modifier
                            .widthIn(max = 560.dp)
                            .fillMaxWidth()
                            .heightIn(max = 320.dp)
                    ) {
                        Column(
                            modifier = Modifier.padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp)
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically
                            ) {
                                Text("Nhật ký phiên", color = AetherColors.TextPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Surface(
                                        onClick = { copyLogsToClipboard() },
                                        shape = CircleShape,
                                        color = AetherColors.Primary
                                    ) {
                                        Text(
                                            text = "Sao chép",
                                            color = AetherColors.OnPrimary,
                                            fontSize = 11.5.sp,
                                            fontWeight = FontWeight.Bold,
                                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp)
                                        )
                                    }
                                    Surface(
                                        onClick = { logOverlayOpen = false },
                                        shape = CircleShape,
                                        color = AetherColors.SurfaceContainerHighest,
                                        modifier = Modifier.size(30.dp)
                                    ) {
                                        Box(contentAlignment = Alignment.Center) {
                                            Icon(Icons.Rounded.Close, "Đóng", tint = AetherColors.TextPrimary, modifier = Modifier.size(16.dp))
                                        }
                                    }
                                }
                            }
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxWidth()
                                    .verticalScroll(rememberScrollState())
                            ) {
                                Text(
                                    text = logTextState,
                                    color = ComposeColor(0xFFC8D0E6),
                                    fontSize = 11.sp,
                                    fontFamily = FontFamily.Monospace,
                                    lineHeight = 15.sp
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    @Composable
    private fun QuickMenuMainLevel() {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = hostNameState,
                        color = AetherColors.TextPrimary,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                    Text(
                        text = "$activeCodecLabel · ${streamConfigState.fps} FPS",
                        color = AetherColors.TextSecondary,
                        fontSize = 11.5.sp,
                        fontFamily = FontFamily.Monospace
                    )
                }
                Surface(
                    onClick = { closeQuickMenuAndApplyPending() },
                    shape = CircleShape,
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.size(36.dp)
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Close, "Đóng menu", tint = AetherColors.TextPrimary, modifier = Modifier.size(18.dp))
                    }
                }
            }

            // Touch / Trackpad Mode Connected Group
            M3ConnectedButtonGroup(
                options = listOf(
                    M3ConnectedOption(true, "Cảm ứng"),
                    M3ConnectedOption(
                        value = false,
                        label = "Trackpad",
                        trailingIcon = Icons.Rounded.Settings,
                        trailingContentDescription = "Cài đặt Trackpad",
                        trailingAction = { quickMenuLevel = 3 }
                    )
                ),
                selected = touchScreenModeState,
                showCheckIcon = false,
                onSelect = { next ->
                    gamepadView.cancelAllActiveInputs()
                    touchScreenModeState = next
                    gamepadView.touchScreenMode = next
                }
            )

            // 2 M3E Large Toggle Buttons (Shape Morphing pill <-> 18dp squircle)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                M3LargeToggleButton(
                    checked = showGamepadState,
                    label = "Tay cầm ảo",
                    icon = Icons.Rounded.SportsEsports,
                    onClick = {
                        showGamepadState = !showGamepadState
                    },
                    modifier = Modifier.weight(1f)
                )
                M3LargeToggleButton(
                    checked = showHudState,
                    label = "Hiện thông số",
                    icon = Icons.Rounded.Speed,
                    onClick = { showHudState = !showHudState },
                    modifier = Modifier.weight(1f),
                    trailingIcon = Icons.Rounded.Settings,
                    trailingContentDescription = "Cài đặt thông số mạng",
                    trailingAction = {
                        quickMenuReturnLevel = 0
                        quickMenuLevel = 2
                    }
                )
            }

            M3LargeToggleButton(
                checked = micEnabledState,
                label = if (micEnabledState) "Mic đang bật" else "Bật Mic",
                icon = if (micEnabledState) Icons.Rounded.Mic else Icons.Rounded.MicOff,
                onClick = { toggleMic() },
                modifier = Modifier.fillMaxWidth()
            )

            // Bottom Actions Row
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Surface(
                    onClick = { quickMenuLevel = 1 },
                    shape = RoundedCornerShape(16.dp),
                    color = AetherColors.SurfaceContainerHighest
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp)
                    ) {
                        Text(
                            text = "Cài đặt nhanh",
                            color = AetherColors.TextPrimary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold
                        )
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                            contentDescription = null,
                            tint = AetherColors.TextSecondary,
                            modifier = Modifier.size(16.dp)
                        )
                    }
                }

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Surface(
                        onClick = {
                            userDisconnected = true
                            finish()
                        },
                        shape = RoundedCornerShape(16.dp),
                        color = AetherColors.ErrorContainer
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Icon(Icons.Rounded.PowerSettingsNew, null, tint = AetherColors.Error, modifier = Modifier.size(15.dp))
                            Text("Ngắt", color = AetherColors.Error, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }

                    Button(
                        onClick = { closeQuickMenuAndApplyPending() },
                        shape = CircleShape,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = AetherColors.Primary,
                            contentColor = AetherColors.OnPrimary
                        ),
                        modifier = Modifier.defaultMinSize(minHeight = 40.dp)
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.PlayArrow,
                            contentDescription = null,
                            tint = AetherColors.OnPrimary,
                            modifier = Modifier.size(16.dp)
                        )
                        Spacer(Modifier.width(4.dp))
                        val hasPending = pendingStreamConfig != null && pendingStreamConfig != streamConfigState
                        Text(
                            text = if (hasPending) "Áp dụng & Tiếp tục" else "Tiếp tục",
                            color = AetherColors.OnPrimary,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold
                        )
                    }
                }
            }
        }
    }

    @Composable
    private fun QuickMenuSettingsLevel() {
        val cfg = pendingStreamConfig ?: streamConfigState
        val hasPending = pendingStreamConfig != null && pendingStreamConfig != streamConfigState
        Column(
            modifier = Modifier
                .padding(18.dp)
                .heightIn(max = 310.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Surface(
                    onClick = { quickMenuLevel = 0 },
                    shape = CircleShape,
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.size(34.dp)
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Quay lại", tint = AetherColors.TextPrimary, modifier = Modifier.size(16.dp))
                    }
                }
                Column {
                    Text("Cài đặt nhanh", color = AetherColors.TextPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                    Text(
                        text = if (hasPending) "Có thay đổi chờ áp dụng khi đóng menu" else "Chỉnh xong, quay lại hoặc đóng menu để áp dụng",
                        color = if (hasPending) AetherColors.Primary else AetherColors.TextSecondary,
                        fontSize = 11.sp
                    )
                }
            }

            // Quality Preset
            Text("Chất lượng hình ảnh", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
            M3ConnectedButtonGroup(
                options = listOf(
                    M3ConnectedOption(QualityPreset.AUTO, "Tự động", icon = Icons.Rounded.AutoAwesome, iconOnly = true),
                    M3ConnectedOption(QualityPreset.LOW, "Tiết kiệm"),
                    M3ConnectedOption(QualityPreset.BALANCED, "Cân bằng"),
                    M3ConnectedOption(QualityPreset.HIGH, "Sắc nét"),
                    M3ConnectedOption(QualityPreset.CUSTOM, "Nâng cao", icon = Icons.Rounded.Tune, iconOnly = true)
                ),
                selected = cfg.qualityPreset,
                onSelect = { pendingStreamConfig = cfg.copy(qualityPreset = it) }
            )

            if (cfg.qualityPreset == QualityPreset.CUSTOM) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween
                ) {
                    Text("Băng thông tối đa", color = AetherColors.TextSecondary, fontSize = 11.sp)
                    Text("${cfg.customBitrateMbps} Mbps", color = AetherColors.Primary, fontSize = 11.sp, fontFamily = FontFamily.Monospace)
                }
                Slider(
                    value = cfg.customBitrateMbps.toFloat(),
                    onValueChange = {
                        val snapped = ((it / 5f).roundToInt() * 5).coerceIn(5, 120)
                        pendingStreamConfig = cfg.copy(customBitrateMbps = snapped)
                    },
                    valueRange = 5f..120f,
                    colors = SliderDefaults.colors(thumbColor = AetherColors.Primary, activeTrackColor = AetherColors.Primary)
                )
            }

            // Virtual Display Graphics Scale (actual Windows desktop resolution)
            val (previewVddW, previewVddH) = computeTargetVddSize(cfg)
            val previewEncPct = cfg.streamScale.percent.coerceIn(50, 100)
            val previewEncW = ((previewVddW * previewEncPct) / 100).coerceIn(320, previewVddW) and 1.inv()
            val previewEncH = ((previewVddH * previewEncPct) / 100).coerceIn(240, previewVddH) and 1.inv()

            if (cfg.useVdd) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text("Scale đồ họa (màn hình ảo)", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                    Text("${previewVddW}×${previewVddH}", color = AetherColors.Primary, fontSize = 10.5.sp, fontFamily = FontFamily.Monospace)
                }
                M3ConnectedButtonGroup(
                    options = listOf(50, 67, 75, 85, 100).map { M3ConnectedOption(it, "$it%") },
                    selected = cfg.vddScalePct,
                    onSelect = { pendingStreamConfig = cfg.copy(vddScalePct = it) }
                )
            }

            // Stream Encode Scale (GPU downscale before encoding; keeps Windows native DPI sharp)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("Scale luồng phát (nén video)", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                Text("→ ${previewEncW}×${previewEncH}", color = AetherColors.Primary, fontSize = 10.5.sp, fontFamily = FontFamily.Monospace)
            }
            M3ConnectedButtonGroup(
                options = StreamScale.entries.map { M3ConnectedOption(it, it.label) },
                selected = cfg.streamScale,
                onSelect = { pendingStreamConfig = cfg.copy(streamScale = it) }
            )

            // FPS
            Text("Tần số quét", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
            M3ConnectedButtonGroup(
                options = listOf(
                    M3ConnectedOption(60, "60 FPS"),
                    M3ConnectedOption(90, "90 FPS"),
                    M3ConnectedOption(120, "120 FPS")
                ),
                selected = cfg.fps,
                onSelect = { pendingStreamConfig = cfg.copy(fps = it) }
            )

            // Codec
            Text("Bộ giải mã video", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
            M3ConnectedButtonGroup(
                options = CodecPref.entries.map { M3ConnectedOption(it, it.label) },
                selected = cfg.codecPref,
                onSelect = { pendingStreamConfig = cfg.copy(codecPref = it) }
            )

            // Display Manager (Multi-monitor live switching + VDD + Privacy blanking)
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Text("Quản lý màn hình", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                Surface(
                    onClick = { AetherNative.nativeRefreshDisplays() },
                    shape = RoundedCornerShape(10.dp),
                    color = ComposeColor(0xFF1A1F2C),
                    border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f))
                ) {
                    Text(
                        "Làm mới",
                        color = AetherColors.Primary,
                        fontSize = 10.5.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(horizontal = 9.dp, vertical = 4.dp)
                    )
                }
            }
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = ComposeColor(0xFF1A1F2C),
                border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
                modifier = Modifier.fillMaxWidth()
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp)
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                "Màn hình ảo (VDD)",
                                color = AetherColors.TextPrimary,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                            Text(
                                if (cfg.useVdd) {
                                    "Tạo màn hình ảo khớp tỉ lệ điện thoại."
                                } else {
                                    "Dùng trực tiếp màn hình vật lý của máy tính."
                                },
                                color = AetherColors.TextSecondary,
                                fontSize = 10.5.sp
                            )
                        }
                        M3ExpressiveSwitch(
                            checked = if (hostDisplaysState.isNotEmpty()) hostVddAttachedState else cfg.useVdd,
                            onCheckedChange = { enabled ->
                                if (hostDisplaysState.isNotEmpty()) {
                                    val enabledCount = hostDisplaysState.count { it.enabled }
                                    if (!enabled && hostVddAttachedState && enabledCount <= 1) {
                                        Toast.makeText(this@AetherStreamActivity, "Phải giữ ít nhất 1 màn hình đang bật", Toast.LENGTH_SHORT).show()
                                    } else {
                                        hostVddAttachedState = enabled
                                        if (!enabled) hostMonitorsBlankedState = false
                                        AetherNative.nativeSetDisplayEnabled("vdd", true, enabled)
                                        val updated = streamConfigState.copy(
                                            useVdd = enabled,
                                            privacyBlankMonitors = if (enabled) streamConfigState.privacyBlankMonitors else false
                                        )
                                        streamConfigState = updated
                                        prefs.saveStreamConfig(updated)
                                        pendingStreamConfig = pendingStreamConfig?.copy(
                                            useVdd = enabled,
                                            privacyBlankMonitors = if (enabled) pendingStreamConfig?.privacyBlankMonitors ?: false else false
                                        )
                                    }
                                } else {
                                    pendingStreamConfig = cfg.copy(
                                        useVdd = enabled,
                                        privacyBlankMonitors = if (enabled) cfg.privacyBlankMonitors else false
                                    )
                                }
                            }
                        )
                    }

                    if (hostDisplaysState.isNotEmpty()) {
                        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            val enabledCount = hostDisplaysState.count { it.enabled }
                            Text(
                                "Danh sách màn hình (${enabledCount}/${hostDisplaysState.size} đang bật) • chạm để chuyển phát",
                                color = AetherColors.TextSecondary,
                                fontSize = 10.5.sp,
                                fontWeight = FontWeight.Medium
                            )
                            hostDisplaysState.forEach { d ->
                                val isActive = d.enabled && d.index == activeDisplayIndexState
                                Surface(
                                    onClick = {
                                        if (!d.enabled) {
                                            Toast.makeText(this@AetherStreamActivity, "Hãy bật màn hình này trước khi phát", Toast.LENGTH_SHORT).show()
                                            return@Surface
                                        }
                                        activeDisplayIndexState = d.index
                                        AetherNative.nativeSwitchDisplay(d.index)
                                        val newTarget = if (d.isVirtual) -1 else d.index
                                        val updated = streamConfigState.copy(targetDisplayIndex = newTarget)
                                        streamConfigState = updated
                                        prefs.saveStreamConfig(updated)
                                        // Keep pendingStreamConfig aligned so live switch never shows "Áp dụng cài đặt"
                                        pendingStreamConfig = pendingStreamConfig?.copy(targetDisplayIndex = newTarget)
                                    },
                                    shape = RoundedCornerShape(12.dp),
                                    color = if (isActive) AetherColors.Primary.copy(alpha = 0.16f) else ComposeColor(0xFF131722),
                                    border = BorderStroke(
                                        1.dp,
                                        if (isActive) AetherColors.Primary.copy(alpha = 0.65f) else ComposeColor.White.copy(alpha = 0.06f)
                                    ),
                                    modifier = Modifier.fillMaxWidth()
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically
                                    ) {
                                        Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                                            Text(
                                                d.name,
                                                color = when {
                                                    !d.enabled -> AetherColors.TextSecondary.copy(alpha = 0.65f)
                                                    isActive -> AetherColors.Primary
                                                    else -> AetherColors.TextPrimary
                                                },
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 1
                                            )
                                            val tag = when {
                                                d.isVirtual -> "Ảo"
                                                d.isPrimary -> "Chính"
                                                else -> "Phụ"
                                            }
                                            val stateLabel = when {
                                                !d.enabled -> "Đang tắt"
                                                isActive -> "Đang phát"
                                                else -> "Đang bật"
                                            }
                                            Text(
                                                "${d.width}×${d.height} • $tag • $stateLabel",
                                                color = if (isActive) AetherColors.Primary.copy(alpha = 0.9f) else AetherColors.TextSecondary,
                                                fontSize = 10.sp,
                                                fontFamily = FontFamily.Monospace
                                            )
                                        }
                                        M3ExpressiveSwitch(
                                            checked = d.enabled,
                                            onCheckedChange = { enableTarget ->
                                                if (!enableTarget && d.enabled && enabledCount <= 1) {
                                                    Toast.makeText(this@AetherStreamActivity, "Phải giữ ít nhất 1 màn hình đang bật", Toast.LENGTH_SHORT).show()
                                                } else {
                                                    hostDisplaysState = hostDisplaysState.map {
                                                        if (it.id == d.id && it.isVirtual == d.isVirtual) it.copy(enabled = enableTarget) else it
                                                    }
                                                    if (d.isVirtual) {
                                                        hostVddAttachedState = enableTarget
                                                        if (!enableTarget) hostMonitorsBlankedState = false
                                                    }
                                                    AetherNative.nativeSetDisplayEnabled(
                                                        d.id.ifBlank { if (d.isVirtual) "vdd" else "" },
                                                        d.isVirtual,
                                                        enableTarget
                                                    )
                                                }
                                            }
                                        )
                                    }
                                }
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                            Text(
                                "Tắt tất cả màn hình thật (Riêng tư)",
                                color = if (cfg.useVdd || hostVddAttachedState) AetherColors.TextPrimary else AetherColors.TextSecondary,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                            Text(
                                if (hostVddAttachedState) {
                                    "Tắt/bật toàn bộ màn hình thật ngay lập tức."
                                } else {
                                    "Cần bật màn hình ảo (VDD) để sử dụng."
                                },
                                color = AetherColors.TextSecondary,
                                fontSize = 10.5.sp
                            )
                        }
                        M3ExpressiveSwitch(
                            checked = if (hostVddAttachedState) hostMonitorsBlankedState else (cfg.privacyBlankMonitors && cfg.useVdd),
                            onCheckedChange = { enabled ->
                                if (hostVddAttachedState) {
                                    hostMonitorsBlankedState = enabled
                                    AetherNative.nativeSetPrivacyBlank(enabled)
                                    val updated = streamConfigState.copy(privacyBlankMonitors = enabled)
                                    streamConfigState = updated
                                    prefs.saveStreamConfig(updated)
                                    pendingStreamConfig = pendingStreamConfig?.copy(privacyBlankMonitors = enabled)
                                } else if (cfg.useVdd) {
                                    pendingStreamConfig = cfg.copy(privacyBlankMonitors = enabled)
                                }
                            }
                        )
                    }
                }
            }

            // Trackpad & Virtual Cursor (applied immediately without reconnect)
            Text("Trackpad & Con trỏ", color = AetherColors.TextSecondary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
            TrackpadSettingsCard()

            // Entry to Advanced Settings & Live Network Metrics
            Surface(
                onClick = {
                    quickMenuReturnLevel = 1
                    quickMenuLevel = 2
                },
                shape = RoundedCornerShape(16.dp),
                color = ComposeColor(0xFF1A1F2C),
                border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
                modifier = Modifier.fillMaxWidth()
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 12.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                        modifier = Modifier.weight(1f)
                    ) {
                        Box(
                            modifier = Modifier
                                .size(34.dp)
                                .background(AetherColors.Primary.copy(alpha = 0.16f), RoundedCornerShape(10.dp)),
                            contentAlignment = Alignment.Center
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.ShowChart,
                                contentDescription = null,
                                tint = AetherColors.Primary,
                                modifier = Modifier.size(18.dp)
                            )
                        }
                        Column {
                            Text(
                                text = "Cài đặt nâng cao & Chỉ số mạng",
                                color = AetherColors.TextPrimary,
                                fontSize = 12.5.sp,
                                fontWeight = FontWeight.SemiBold
                            )
                            val rttText = if (currentRttMs >= 0f) {
                                "${String.format(Locale.US, "%.1f", currentRttMs)} ms"
                            } else {
                                "--"
                            }
                            Text(
                                text = "Độ trễ: $rttText · Mất gói: ${String.format(Locale.US, "%.1f", currentLossPct)}%",
                                color = AetherColors.TextSecondary,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace
                            )
                        }
                    }
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                        contentDescription = null,
                        tint = AetherColors.TextSecondary,
                        modifier = Modifier.size(18.dp)
                    )
                }
            }

            // Utility log buttons
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Surface(
                    onClick = { copyLogsToClipboard() },
                    shape = RoundedCornerShape(14.dp),
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.weight(1f)
                ) {
                    Row(
                        modifier = Modifier.padding(vertical = 10.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.ContentCopy, null, tint = AetherColors.TextPrimary, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Sao chép log", color = AetherColors.TextPrimary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                Surface(
                    onClick = {
                        closeQuickMenuAndApplyPending()
                        logOverlayOpen = true
                    },
                    shape = RoundedCornerShape(14.dp),
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.weight(1f)
                ) {
                    Row(
                        modifier = Modifier.padding(vertical = 10.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.Description, null, tint = AetherColors.TextPrimary, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(6.dp))
                        Text("Xem nhật ký", color = AetherColors.TextPrimary, fontSize = 11.5.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }
    }

    @Composable
    private fun TrackpadSettingsCard() {
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = ComposeColor(0xFF141824),
            border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = "Độ nhạy Trackpad",
                            color = AetherColors.TextPrimary,
                            fontSize = 12.5.sp,
                            fontWeight = FontWeight.SemiBold
                        )
                        Surface(
                            shape = CircleShape,
                            color = AetherColors.Primary.copy(alpha = 0.16f)
                        ) {
                            Text(
                                text = String.format(Locale.US, "%.1fx", trackpadSensitivityState),
                                color = AetherColors.Primary,
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Bold,
                                fontFamily = FontFamily.Monospace,
                                modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
                            )
                        }
                    }
                    Slider(
                        value = trackpadSensitivityState,
                        onValueChange = { raw ->
                            val snapped = ((raw * 10f).roundToInt() / 10f).coerceIn(0.4f, 3.0f)
                            trackpadSensitivityState = snapped
                            gamepadView.trackpadSensitivity = snapped
                            val updated = streamConfigState.copy(trackpadSensitivity = snapped)
                            streamConfigState = updated
                            pendingStreamConfig = pendingStreamConfig?.copy(trackpadSensitivity = snapped)
                            prefs.saveStreamConfig(updated)
                        },
                        valueRange = 0.4f..3.0f,
                        colors = SliderDefaults.colors(
                            thumbColor = AetherColors.Primary,
                            activeTrackColor = AetherColors.Primary,
                            inactiveTrackColor = AetherColors.SurfaceContainerHighest
                        ),
                        modifier = Modifier.fillMaxWidth()
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                        Text(
                            text = "Con trỏ ảo cục bộ (0ms)",
                            color = AetherColors.TextPrimary,
                            fontSize = 12.5.sp,
                            fontWeight = FontWeight.SemiBold
                        )
                        Text(
                            text = "Chuột ảo chạy mượt trước, chuột thật bám theo",
                            color = AetherColors.TextSecondary,
                            fontSize = 10.5.sp
                        )
                    }
                    M3ExpressiveSwitch(
                        checked = trackpadLocalCursorState,
                        onCheckedChange = { enabled ->
                            trackpadLocalCursorState = enabled
                            gamepadView.localCursorEnabled = enabled
                            val updated = streamConfigState.copy(trackpadLocalCursor = enabled)
                            streamConfigState = updated
                            pendingStreamConfig = pendingStreamConfig?.copy(trackpadLocalCursor = enabled)
                            prefs.saveStreamConfig(updated)
                        }
                    )
                }
            }
        }
    }

    @Composable
    private fun QuickMenuTrackpadSettingsLevel() {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Surface(
                    onClick = { quickMenuLevel = 0 },
                    shape = CircleShape,
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.size(34.dp)
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Quay lại", tint = AetherColors.TextPrimary, modifier = Modifier.size(16.dp))
                    }
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text("Trackpad & Con trỏ", color = AetherColors.TextPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                    Text(
                        text = "Áp dụng tức thì, không cần kết nối lại",
                        color = AetherColors.TextSecondary,
                        fontSize = 11.sp
                    )
                }
            }
            TrackpadSettingsCard()
        }
    }

    @Composable
    private fun QuickMenuAdvancedMetricsLevel() {
        val rttColor = when {
            currentRttMs < 0f -> AetherColors.TextPrimary
            currentRttMs < 25f -> ComposeColor(0xFF34D399)
            currentRttMs <= 60f -> ComposeColor(0xFFFBBF24)
            else -> AetherColors.Error
        }
        val lossColor = when {
            currentLossPct < 0.2f -> ComposeColor(0xFF34D399)
            currentLossPct <= 2.0f -> ComposeColor(0xFFFBBF24)
            else -> AetherColors.Error
        }

        Column(
            modifier = Modifier
                .padding(18.dp)
                .heightIn(max = 360.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Surface(
                    onClick = { quickMenuLevel = quickMenuReturnLevel },
                    shape = CircleShape,
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.size(34.dp)
                ) {
                    Box(contentAlignment = Alignment.Center) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Quay lại", tint = AetherColors.TextPrimary, modifier = Modifier.size(16.dp))
                    }
                }
                Column(modifier = Modifier.weight(1f)) {
                    Text("Cài đặt nâng cao & Chỉ số", color = AetherColors.TextPrimary, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                    Text(
                        text = "Cập nhật trực tiếp 2 Hz · ${latencyHistory.size * 0.5f}s gần nhất",
                        color = AetherColors.TextSecondary,
                        fontSize = 11.sp
                    )
                }
            }

            // 4 KPI Metric Tiles (2x2)
            val videoColor = when {
                currentVideoMs < 0f -> AetherColors.TextPrimary
                currentVideoMs < 10f -> ComposeColor(0xFF34D399)
                currentVideoMs <= 20f -> ComposeColor(0xFFFBBF24)
                else -> AetherColors.Error
            }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MetricKpiTile(
                        title = "Độ trễ NET (Ping/Pong)",
                        value = if (currentRttMs >= 0f) "${String.format(Locale.US, "%.1f", currentRttMs)} ms" else "--",
                        subtitle = "Jitter ±${String.format(Locale.US, "%.1f", currentJitterMs)} ms",
                        accent = rttColor,
                        modifier = Modifier.weight(1f)
                    )
                    MetricKpiTile(
                        title = "Độ trễ Video (Host)",
                        value = if (currentVideoMs >= 0f) "${String.format(Locale.US, "%.1f", currentVideoMs)} ms" else "--",
                        subtitle = "Capture + Encode",
                        accent = videoColor,
                        modifier = Modifier.weight(1f)
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    MetricKpiTile(
                        title = "Mất gói (Packet Loss)",
                        value = "${String.format(Locale.US, "%.1f", currentLossPct)}%",
                        subtitle = "UDP / Khung hình",
                        accent = lossColor,
                        modifier = Modifier.weight(1f)
                    )
                    MetricKpiTile(
                        title = "Băng thông & FPS",
                        value = "${String.format(Locale.US, "%.1f", currentBitrateKbps / 1000f)} Mbps",
                        subtitle = "$liveFpsState FPS · $activeCodecLabel",
                        accent = AetherColors.Primary,
                        modifier = Modifier.weight(1f)
                    )
                }
            }

            // Live NET Latency Chart
            val latMin = latencyHistory.minOrNull() ?: 0f
            val latAvg = if (latencyHistory.isNotEmpty()) latencyHistory.average().toFloat() else 0f
            val latMax = latencyHistory.maxOrNull() ?: 0f
            MetricSparklineChart(
                title = "Biểu đồ Độ trễ NET (ms)",
                summary = if (latencyHistory.isNotEmpty()) {
                    "Min ${String.format(Locale.US, "%.0f", latMin)} · TB ${String.format(Locale.US, "%.1f", latAvg)} · Max ${String.format(Locale.US, "%.0f", latMax)}"
                } else {
                    "Đang chờ Ping/Pong…"
                },
                samples = latencyHistory,
                lineColor = rttColor.takeIf { currentRttMs >= 0f } ?: AetherColors.Primary,
                minCeiling = 30f
            )

            // Live Video Latency Chart
            val vidAvg = if (videoLatencyHistory.isNotEmpty()) videoLatencyHistory.average().toFloat() else 0f
            val vidMax = videoLatencyHistory.maxOrNull() ?: 0f
            MetricSparklineChart(
                title = "Biểu đồ Độ trễ Video (ms)",
                summary = if (videoLatencyHistory.isNotEmpty()) {
                    "TB ${String.format(Locale.US, "%.1f", vidAvg)} · Max ${String.format(Locale.US, "%.1f", vidMax)}"
                } else {
                    "Đang chờ dữ liệu Host…"
                },
                samples = videoLatencyHistory,
                lineColor = videoColor.takeIf { currentVideoMs >= 0f } ?: ComposeColor(0xFF60A5FA),
                minCeiling = 20f
            )

            // Live Packet Loss Chart
            val lossAvg = if (lossHistory.isNotEmpty()) lossHistory.average().toFloat() else 0f
            val lossMax = lossHistory.maxOrNull() ?: 0f
            MetricSparklineChart(
                title = "Biểu đồ Mất gói (%)",
                summary = if (lossHistory.isNotEmpty()) {
                    "TB ${String.format(Locale.US, "%.1f", lossAvg)}% · Đỉnh ${String.format(Locale.US, "%.1f", lossMax)}%"
                } else {
                    "Đang đo…"
                },
                samples = lossHistory,
                lineColor = if (lossMax > 2.0f) AetherColors.Error else ComposeColor(0xFFFBBF24),
                minCeiling = 5f
            )

            // Customizable HUD Overlay Options
            HudOverlayConfigCard()

            // Advanced actions
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                Surface(
                    onClick = {
                        AetherNative.nativeRequestIdr()
                        Toast.makeText(this@AetherStreamActivity, "Đã gửi yêu cầu khung hình mới (IDR)", Toast.LENGTH_SHORT).show()
                    },
                    shape = RoundedCornerShape(14.dp),
                    color = AetherColors.Primary.copy(alpha = 0.16f),
                    modifier = Modifier.weight(1f)
                ) {
                    Row(
                        modifier = Modifier.padding(vertical = 10.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.Refresh, null, tint = AetherColors.Primary, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(5.dp))
                        Text("Làm mới IDR", color = AetherColors.Primary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                Surface(
                    onClick = { copyLogsToClipboard() },
                    shape = RoundedCornerShape(14.dp),
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.weight(1f)
                ) {
                    Row(
                        modifier = Modifier.padding(vertical = 10.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.ContentCopy, null, tint = AetherColors.TextPrimary, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(5.dp))
                        Text("Copy log", color = AetherColors.TextPrimary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
                Surface(
                    onClick = {
                        closeQuickMenuAndApplyPending()
                        logOverlayOpen = true
                    },
                    shape = RoundedCornerShape(14.dp),
                    color = AetherColors.SurfaceContainerHighest,
                    modifier = Modifier.weight(1f)
                ) {
                    Row(
                        modifier = Modifier.padding(vertical = 10.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Icon(Icons.Rounded.Description, null, tint = AetherColors.TextPrimary, modifier = Modifier.size(14.dp))
                        Spacer(Modifier.width(5.dp))
                        Text("Nhật ký", color = AetherColors.TextPrimary, fontSize = 11.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }
    }

    private fun persistHudConfig(transform: (StreamConfig) -> StreamConfig) {
        val updated = transform(streamConfigState)
        streamConfigState = updated
        pendingStreamConfig = pendingStreamConfig?.let(transform)
        prefs.saveStreamConfig(updated)
    }

    @Composable
    private fun StreamMetricsOverlay() {
        val netColor = when {
            currentRttMs < 0f -> AetherColors.TextSecondary
            currentRttMs < 20f -> ComposeColor(0xFF34D399)
            currentRttMs <= 45f -> ComposeColor(0xFFFBBF24)
            else -> AetherColors.Error
        }
        val vidColor = when {
            currentVideoMs < 0f -> AetherColors.TextSecondary
            currentVideoMs < 10f -> ComposeColor(0xFF34D399)
            currentVideoMs <= 20f -> ComposeColor(0xFFFBBF24)
            else -> AetherColors.Error
        }

        Surface(
            shape = RoundedCornerShape(if (hudCollapsedState) 20.dp else 14.dp),
            color = ComposeColor(0xD9101219),
            border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.09f))
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                verticalArrangement = Arrangement.spacedBy(5.dp)
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    if (hudCollapsedState) {
                        val compactText = when {
                            hudShowNetMsState && currentRttMs >= 0f ->
                                "NET ${String.format(Locale.US, "%.0f", currentRttMs)}ms"
                            hudShowFpsState -> "$liveFpsState FPS"
                            else -> "HUD"
                        }
                        Text(
                            text = compactText,
                            color = if (hudShowNetMsState) netColor else AetherColors.TextPrimary,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold
                        )
                    } else {
                        val hudParts = buildList {
                            if (hudShowCodecState) add(activeCodecLabel)
                            if (hudShowFpsState) add("$liveFpsState FPS")
                            if (hudShowNetMsState) {
                                add(
                                    if (currentRttMs >= 0f) {
                                        "NET ${String.format(Locale.US, "%.0f", currentRttMs)}ms"
                                    } else "NET --"
                                )
                            }
                            if (hudShowVideoMsState) {
                                add(
                                    if (currentVideoMs >= 0f) {
                                        "VID ${String.format(Locale.US, "%.0f", currentVideoMs)}ms"
                                    } else "VID --"
                                )
                            }
                            if (hudShowJitterState) {
                                add("±${String.format(Locale.US, "%.1f", currentJitterMs)}ms")
                            }
                            if (hudShowLossState) {
                                add("${String.format(Locale.US, "%.1f", currentLossPct)}%")
                            }
                            if (hudShowBitrateState) {
                                add("${String.format(Locale.US, "%.1f", currentBitrateKbps / 1000f)}Mbps")
                            }
                        }
                        Text(
                            text = if (hudParts.isNotEmpty()) hudParts.joinToString(" · ") else "HUD",
                            color = AetherColors.TextPrimary,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.Medium
                        )
                    }

                    Box(
                        modifier = Modifier
                            .size(20.dp)
                            .background(ComposeColor.White.copy(alpha = 0.08f), CircleShape)
                            .clickable {
                                val next = !hudCollapsedState
                                hudCollapsedState = next
                                persistHudConfig { it.copy(hudCollapsed = next) }
                            },
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(
                            imageVector = if (hudCollapsedState) Icons.Rounded.ExpandMore else Icons.Rounded.ExpandLess,
                            contentDescription = if (hudCollapsedState) "Mở rộng HUD" else "Thu gọn HUD",
                            tint = AetherColors.TextSecondary,
                            modifier = Modifier.size(14.dp)
                        )
                    }
                }

                if (!hudCollapsedState && hudShowMiniChartState && (latencyHistory.isNotEmpty() || videoLatencyHistory.isNotEmpty())) {
                    val maxVal = maxOf(
                        latencyHistory.maxOrNull() ?: 0f,
                        videoLatencyHistory.maxOrNull() ?: 0f,
                        25f
                    )
                    Canvas(
                        modifier = Modifier
                            .width(176.dp)
                            .height(26.dp)
                    ) {
                        fun drawMiniLine(samples: List<Float>, color: ComposeColor) {
                            if (samples.size < 2) return
                            val stepX = size.width / (samples.size - 1).coerceAtLeast(1)
                            val path = Path()
                            samples.forEachIndexed { idx, v ->
                                val x = idx * stepX
                                val y = size.height - ((v / maxVal).coerceIn(0f, 1f) * (size.height - 2f)) - 1f
                                if (idx == 0) path.moveTo(x, y) else path.lineTo(x, y)
                            }
                            drawPath(
                                path = path,
                                color = color,
                                style = Stroke(width = 1.6.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round)
                            )
                        }
                        drawLine(
                            color = ComposeColor.White.copy(alpha = 0.08f),
                            start = Offset(0f, size.height * 0.5f),
                            end = Offset(size.width, size.height * 0.5f),
                            strokeWidth = 0.7.dp.toPx()
                        )
                        drawMiniLine(latencyHistory, netColor)
                        drawMiniLine(videoLatencyHistory, vidColor)
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(
                            text = "━ NET",
                            color = netColor,
                            fontSize = 9.sp,
                            fontFamily = FontFamily.Monospace
                        )
                        Text(
                            text = "━ VID",
                            color = vidColor,
                            fontSize = 9.sp,
                            fontFamily = FontFamily.Monospace
                        )
                    }
                }
            }
        }
    }

    @OptIn(ExperimentalLayoutApi::class)
    @Composable
    private fun HudOverlayConfigCard() {
        Surface(
            shape = RoundedCornerShape(16.dp),
            color = ComposeColor(0xFF141824),
            border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.08f)),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Text(
                    text = "Tùy chỉnh lớp phủ thông số (HUD)",
                    color = AetherColors.TextPrimary,
                    fontSize = 12.5.sp,
                    fontWeight = FontWeight.SemiBold
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    HudMetricChip("FPS", hudShowFpsState) {
                        val next = !hudShowFpsState
                        hudShowFpsState = next
                        persistHudConfig { it.copy(hudShowFps = next) }
                    }
                    HudMetricChip("NET ms", hudShowNetMsState) {
                        val next = !hudShowNetMsState
                        hudShowNetMsState = next
                        persistHudConfig { it.copy(hudShowNetMs = next) }
                    }
                    HudMetricChip("Video ms", hudShowVideoMsState) {
                        val next = !hudShowVideoMsState
                        hudShowVideoMsState = next
                        persistHudConfig { it.copy(hudShowVideoMs = next) }
                    }
                    HudMetricChip("Mất gói", hudShowLossState) {
                        val next = !hudShowLossState
                        hudShowLossState = next
                        persistHudConfig { it.copy(hudShowLoss = next) }
                    }
                    HudMetricChip("Bitrate", hudShowBitrateState) {
                        val next = !hudShowBitrateState
                        hudShowBitrateState = next
                        persistHudConfig { it.copy(hudShowBitrate = next) }
                    }
                    HudMetricChip("Jitter", hudShowJitterState) {
                        val next = !hudShowJitterState
                        hudShowJitterState = next
                        persistHudConfig { it.copy(hudShowJitter = next) }
                    }
                    HudMetricChip("Codec", hudShowCodecState) {
                        val next = !hudShowCodecState
                        hudShowCodecState = next
                        persistHudConfig { it.copy(hudShowCodec = next) }
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                        Text("Biểu đồ thu nhỏ trên HUD", color = AetherColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                        Text("Hiện đường NET & Video trực tiếp", color = AetherColors.TextSecondary, fontSize = 10.sp)
                    }
                    M3ExpressiveSwitch(
                        checked = hudShowMiniChartState,
                        onCheckedChange = { enabled ->
                            hudShowMiniChartState = enabled
                            persistHudConfig { it.copy(hudShowMiniChart = enabled) }
                        }
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 10.dp)) {
                        Text("Thu gọn HUD", color = AetherColors.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.Medium)
                        Text("Hoặc bấm nút mũi tên ngay trên HUD", color = AetherColors.TextSecondary, fontSize = 10.sp)
                    }
                    M3ExpressiveSwitch(
                        checked = hudCollapsedState,
                        onCheckedChange = { enabled ->
                            hudCollapsedState = enabled
                            persistHudConfig { it.copy(hudCollapsed = enabled) }
                        }
                    )
                }
            }
        }
    }

    @Composable
    private fun HudMetricChip(label: String, selected: Boolean, onClick: () -> Unit) {
        Surface(
            onClick = onClick,
            shape = CircleShape,
            color = if (selected) AetherColors.Primary.copy(alpha = 0.22f) else AetherColors.SurfaceContainerHighest,
            border = BorderStroke(
                1.dp,
                if (selected) AetherColors.Primary.copy(alpha = 0.65f) else ComposeColor.White.copy(alpha = 0.08f)
            )
        ) {
            Text(
                text = label,
                color = if (selected) AetherColors.Primary else AetherColors.TextSecondary,
                fontSize = 11.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp)
            )
        }
    }

    @Composable
    private fun MetricKpiTile(
        title: String,
        value: String,
        subtitle: String,
        accent: ComposeColor,
        modifier: Modifier = Modifier
    ) {
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = ComposeColor(0xFF1A1F2C),
            border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.06f)),
            modifier = modifier
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp)
            ) {
                Text(
                    text = title,
                    color = AetherColors.TextSecondary,
                    fontSize = 10.5.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
                Text(
                    text = value,
                    color = accent,
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace
                )
                Text(
                    text = subtitle,
                    color = ComposeColor(0xFF8B93A7),
                    fontSize = 10.sp,
                    fontFamily = FontFamily.Monospace,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis
                )
            }
        }
    }

    @Composable
    private fun MetricSparklineChart(
        title: String,
        summary: String,
        samples: List<Float>,
        lineColor: ComposeColor,
        minCeiling: Float,
        modifier: Modifier = Modifier
    ) {
        Surface(
            shape = RoundedCornerShape(14.dp),
            color = ComposeColor(0xFF161A25),
            border = BorderStroke(1.dp, ComposeColor.White.copy(alpha = 0.06f)),
            modifier = modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Text(
                        text = title,
                        color = AetherColors.TextPrimary,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.SemiBold
                    )
                    Text(
                        text = summary,
                        color = AetherColors.TextSecondary,
                        fontSize = 10.sp,
                        fontFamily = FontFamily.Monospace
                    )
                }

                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(68.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Canvas(modifier = Modifier.fillMaxSize()) {
                        val w = size.width
                        val h = size.height
                        val gridColor = ComposeColor.White.copy(alpha = 0.07f)
                        for (i in 0..2) {
                            val gy = h * (i / 2f)
                            drawLine(gridColor, Offset(0f, gy), Offset(w, gy), strokeWidth = 1.dp.toPx())
                        }
                        if (samples.size < 2) {
                            drawLine(
                                lineColor.copy(alpha = 0.35f),
                                Offset(0f, h - 2.dp.toPx()),
                                Offset(w, h - 2.dp.toPx()),
                                strokeWidth = 1.5.dp.toPx()
                            )
                            return@Canvas
                        }
                        val ceiling = maxOf(minCeiling, (samples.maxOrNull() ?: 0f) * 1.25f)
                        val padV = 4.dp.toPx()
                        val usableH = (h - padV * 2f).coerceAtLeast(1f)
                        val stepX = w / (samples.size - 1).coerceAtLeast(1).toFloat()

                        val linePath = Path()
                        val fillPath = Path()
                        var lastPt = Offset.Zero
                        samples.forEachIndexed { idx, value ->
                            val x = idx * stepX
                            val norm = (value / ceiling).coerceIn(0f, 1f)
                            val y = h - padV - norm * usableH
                            if (idx == 0) {
                                linePath.moveTo(x, y)
                                fillPath.moveTo(x, h)
                                fillPath.lineTo(x, y)
                            } else {
                                linePath.lineTo(x, y)
                                fillPath.lineTo(x, y)
                            }
                            lastPt = Offset(x, y)
                        }
                        fillPath.lineTo(lastPt.x, h)
                        fillPath.close()

                        drawPath(
                            path = fillPath,
                            brush = Brush.verticalGradient(
                                colors = listOf(
                                    lineColor.copy(alpha = 0.32f),
                                    lineColor.copy(alpha = 0.02f)
                                )
                            )
                        )
                        drawPath(
                            path = linePath,
                            color = lineColor,
                            style = Stroke(
                                width = 2.dp.toPx(),
                                cap = StrokeCap.Round,
                                join = StrokeJoin.Round
                            )
                        )
                        drawCircle(
                            color = lineColor.copy(alpha = 0.30f),
                            radius = 6.dp.toPx(),
                            center = lastPt
                        )
                        drawCircle(
                            color = lineColor,
                            radius = 3.dp.toPx(),
                            center = lastPt
                        )
                    }
                    if (samples.size < 2) {
                        Text(
                            text = "Đang thu thập dữ liệu…",
                            color = ComposeColor(0xFF7B8398),
                            fontSize = 10.5.sp
                        )
                    }
                }
            }
        }
    }

    private fun enableImmersiveFullscreen() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            window.insetsController?.let { ctrl ->
                ctrl.hide(WindowInsets.Type.statusBars() or WindowInsets.Type.navigationBars())
                ctrl.systemBarsBehavior = WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            @Suppress("DEPRECATION")
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                    or View.SYSTEM_UI_FLAG_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                    or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                )
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) enableImmersiveFullscreen()
    }

    private fun applyDisplayRefreshRate(targetFps: Int) {
        val clampedFps = targetFps.coerceIn(30, 240).toFloat()
        try {
            val activeDisplay = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                display
            } else {
                @Suppress("DEPRECATION")
                windowManager.defaultDisplay
            }
            if (activeDisplay != null) {
                val curMode = activeDisplay.mode
                val bestMode = activeDisplay.supportedModes
                    .filter { it.physicalWidth == curMode.physicalWidth && it.physicalHeight == curMode.physicalHeight }
                    .minByOrNull { mode ->
                        val diff = kotlin.math.abs(mode.refreshRate - clampedFps)
                        // Prefer exact/higher refresh rate over lower if equidistant
                        if (mode.refreshRate + 0.5f >= clampedFps) diff else diff + 100f
                    }
                val lp = window.attributes
                if (bestMode != null) {
                    lp.preferredDisplayModeId = bestMode.modeId
                }
                lp.preferredRefreshRate = clampedFps
                window.attributes = lp
            }
        } catch (_: Throwable) {
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            surface?.takeIf { it.isValid }?.let { s ->
                try {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                        s.setFrameRate(
                            clampedFps,
                            Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                            Surface.CHANGE_FRAME_RATE_ALWAYS
                        )
                    } else {
                        s.setFrameRate(
                            clampedFps,
                            Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE
                        )
                    }
                } catch (_: Throwable) {
                }
            }
        }
    }

    private fun startDecodeThread() {
        if (decodeRunning && decodeThread?.isAlive == true) return
        decodeRunning = true
        decodeThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY)
            while (decodeRunning) {
                val frame = try {
                    decodeQueue.take()
                } catch (_: InterruptedException) {
                    break
                }
                if (!decodeRunning) break
                submitVideoFrame(frame)
            }
        }, "AetherVideoDecoder").apply { start() }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        surface = holder.surface
        applyDisplayRefreshRate(streamConfigState.fps)
        if (sessionStarted || isFinishing) return
        userDisconnected = false
        reconnectAttempt = 0
        reconnectFailed = false
        handshakeStage = 0
        firstInputLogged = false
        firstRenderLogged = false
        dropUntilIdr = false
        startDecodeThread()
        startSessionLoop()
    }

    private fun computeTargetVddSize(cfg: StreamConfig): Pair<Int, Int> {
        val dm = resources.displayMetrics
        val nativeW = maxOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(1280)
        val nativeH = minOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(720)
        val (baseW, baseH) = when (cfg.vddResolution) {
            app.aether.stream.data.VddResolution.QHD -> 2560 to 1440
            app.aether.stream.data.VddResolution.FHD -> 1920 to 1080
            app.aether.stream.data.VddResolution.HD -> 1280 to 720
            app.aether.stream.data.VddResolution.NATIVE -> nativeW to nativeH
        }
        val pct = cfg.vddScalePct.coerceIn(50, 100)
        val scaledW = ((baseW * pct) / 100).coerceIn(640, 3840) and 1.inv()
        val scaledH = ((baseH * pct) / 100).coerceIn(480, 2160) and 1.inv()
        return scaledW to scaledH
    }

    private fun startSessionLoop() {
        sessionStarted = true
        handshakeStage = 0

        val cfg = streamConfigState
        val directIp = intent.getStringExtra("direct_ip") ?: ""
        val signalUrl = intent.getStringExtra("signal_url") ?: "https://bwfoyyxgiqpsdjkfniml.supabase.co"
        val stunAddr = intent.getStringExtra("stun_addr") ?: "stun.l.google.com:19302"
        val googleToken = intent.getStringExtra("google_token") ?: "dev:owner"
        val targetId = intent.getStringExtra("target_id") ?: "aether-win-host"
        val inviteCode = intent.getStringExtra("invite_code") ?: ""
        val maxFps = cfg.fps.coerceIn(30, 240)
        val useVdd = cfg.useVdd
        val codecPref = cfg.codecPref.index

        val hw = HardwareDecoderProbe.probe()
        val allowAv1 = hw.hasAv1 && (codecPref == 3)
        val allowHevc = hw.hasHevc && (codecPref == 0 || codecPref == 1)
        val allowH264 = hw.hasH264 && (codecPref == 0 || codecPref == 2 || (!allowAv1 && !allowHevc))
        val dm = resources.displayMetrics
        val (vddW, vddH) = computeTargetVddSize(cfg)
        val maxBitrateKbps = cfg.effectiveMaxBitrateKbps()
        val encodeScalePct = cfg.streamScale.percent.coerceIn(50, 100)
        val privacyFlag = if (useVdd && cfg.privacyBlankMonitors) 1 else 0
        val targetDisplayIdx = if (useVdd) -1 else cfg.targetDisplayIndex
        val capsJson = AetherNative.buildCapabilitiesJson(
            allowAv1, allowHevc, allowH264, hw.supports10Bit, false,
            vddW, vddH, maxFps, useVdd, maxBitrateKbps, encodeScalePct, privacyFlag, targetDisplayIdx
        )
        onLog("StartSession display=${dm.widthPixels}x${dm.heightPixels} vdd=$useVdd(${vddW}x${vddH} [${cfg.vddScalePct}%] -> encode ${encodeScalePct}% privacy=${cfg.privacyBlankMonitors} targetDisplay=$targetDisplayIdx @${maxFps}fps, codec=${cfg.codecPref.label}, max=${maxBitrateKbps}kbps) target='$targetId'")

        val predCodecId = when {
            allowAv1 -> 0
            allowHevc -> 1
            else -> 2
        }
        prewarmMediaCodecAsync(predCodecId, vddW, vddH)

        streamThread = thread(name = "aether-stream") {
            val maxRetries = 3
            var attempt = 0
            while (!userDisconnected && !isFinishing) {
                val attemptStartedMs = System.currentTimeMillis()
                val cachedLanAddr = if (isLanTransportActive() && targetId.isNotBlank()) {
                    prefs.getCachedLanAddr(targetId)
                } else {
                    ""
                }
                val effectiveDirectIp = when {
                    directIp.isNotBlank() && isLanTransportActive() && attempt == 0 -> directIp
                    cachedLanAddr.isNotBlank() && isLanTransportActive() && attempt == 0 -> cachedLanAddr
                    else -> ""
                }
                onLog("Connect attempt=${attempt + 1} directIp='${effectiveDirectIp.ifEmpty { "<signaling>" }}'")
                runOnUiThread { if (handshakeStage == 0) handshakeStage = 1 }
                val ok = AetherNative.nativeStartSession(
                    effectiveDirectIp, signalUrl, stunAddr, googleToken, targetId, inviteCode, capsJson, this
                )
                if (ok || userDisconnected || isFinishing || surface?.isValid != true) {
                    break
                }
                if (System.currentTimeMillis() - attemptStartedMs > 10_000L) {
                    attempt = 0
                }
                attempt++
                if (attempt > maxRetries) {
                    runOnUiThread {
                        reconnectAttempt = 0
                        reconnectFailed = true
                    }
                    break
                }
                val delayMs = (attempt * 2000L).coerceAtMost(6000L)
                onLog("Session interrupted; auto-reconnecting ($attempt/$maxRetries) in ${delayMs}ms...")
                runOnUiThread { reconnectAttempt = attempt }
                try {
                    Thread.sleep(delayMs)
                } catch (_: InterruptedException) {
                    break
                }
            }
        }
    }

    override fun onLog(msg: String) {
        Log.i("AetherStream", msg)
        val snapshot = synchronized(logLines) {
            logLines.append(msg).append('\n')
            if (logLines.length > 16_384) {
                logLines.delete(0, logLines.length - 12_288)
            }
            logLines.toString()
        }
        runOnUiThread { logTextState = snapshot }
    }

    override fun onMetrics(rttMs: Float, jitterMs: Float, lossPct: Float, bitrateKbps: Int) {
        runOnUiThread {
            currentRttMs = rttMs
            currentJitterMs = jitterMs
            currentLossPct = lossPct.coerceIn(0f, 100f)
            currentBitrateKbps = bitrateKbps.coerceAtLeast(0)
            if (rttMs >= 0f) {
                val nextLat = (latencyHistory + rttMs).takeLast(40)
                latencyHistory = nextLat
            }
            val nextLoss = (lossHistory + lossPct.coerceIn(0f, 100f)).takeLast(40)
            lossHistory = nextLoss
        }
    }

    override fun onVideoLatency(videoMs: Float) {
        runOnUiThread {
            currentVideoMs = videoMs.coerceAtLeast(0f)
            videoLatencyHistory = (videoLatencyHistory + currentVideoMs).takeLast(40)
        }
    }

    override fun onCursorShape(width: Int, height: Int, hotspotX: Int, hotspotY: Int, rgba: ByteArray) {
        runOnUiThread {
            if (::gamepadView.isInitialized) {
                gamepadView.setCursorShape(width, height, hotspotX, hotspotY, rgba)
            }
        }
    }

    override fun onDisplayList(displaysJson: String, activeIndex: Int, vddAttached: Boolean, monitorsBlanked: Boolean) {
        val parsed = mutableListOf<HostDisplayInfo>()
        try {
            val arr = org.json.JSONArray(displaysJson)
            for (i in 0 until arr.length()) {
                val obj = arr.getJSONObject(i)
                parsed.add(
                    HostDisplayInfo(
                        index = obj.optInt("index", i),
                        id = obj.optString("id", ""),
                        name = obj.optString("name", "Display ${i + 1}"),
                        width = obj.optInt("width", 0),
                        height = obj.optInt("height", 0),
                        left = obj.optInt("left", 0),
                        top = obj.optInt("top", 0),
                        isPrimary = obj.optBoolean("is_primary", false),
                        isVirtual = obj.optBoolean("is_virtual", false),
                        enabled = obj.optBoolean("enabled", true)
                    )
                )
            }
        } catch (e: Exception) {
            onLog("Failed to parse display list JSON: ${e.message}")
        }
        runOnUiThread {
            hostDisplaysState = parsed
            activeDisplayIndexState = activeIndex
            hostVddAttachedState = vddAttached
            hostMonitorsBlankedState = monitorsBlanked
        }
    }

    override fun onLanEndpoint(addr: String) {
        val devId = intent.getStringExtra("target_id")?.trim().orEmpty()
        if (devId.isNotBlank() && addr.isNotBlank()) {
            prefs.setCachedLanAddr(devId, addr)
            onLog("Cached LAN endpoint for $devId -> $addr")
        }
    }

    private fun codecMimeAndLabel(codecId: Int): Pair<String, String> = when (codecId) {
        0 -> MediaFormat.MIMETYPE_VIDEO_AV1 to "AV1"
        1 -> MediaFormat.MIMETYPE_VIDEO_HEVC to "HEVC"
        else -> MediaFormat.MIMETYPE_VIDEO_AVC to "H.264"
    }

    private fun createConfiguredCodec(mime: String, width: Int, height: Int, targetSurface: Surface): MediaCodec? {
        return try {
            val format = MediaFormat.createVideoFormat(mime, width, height).apply {
                setInteger(MediaFormat.KEY_PRIORITY, 0)
                setInteger(MediaFormat.KEY_OPERATING_RATE, Short.MAX_VALUE.toInt())
                setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
                setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                    setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                }
                setInteger("vendor.qti-ext-dec-low-latency.enable", 1)
                setInteger("vendor.mtk.ext.vdec.low-latency", 1)
                setInteger("vdec-lowlatency", 1)
            }
            MediaCodec.createDecoderByType(mime).apply {
                configure(format, targetSurface, null, 0)
                start()
            }
        } catch (t: Throwable) {
            onLog("MediaCodec low-latency init failed (${t.message}), retrying basic format...")
            try {
                val maxFps = streamConfigState.fps.coerceIn(30, 240)
                val basic = MediaFormat.createVideoFormat(mime, width, height).apply {
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                    setInteger(MediaFormat.KEY_OPERATING_RATE, maxFps)
                    setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709)
                    setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED)
                    setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO)
                }
                MediaCodec.createDecoderByType(mime).apply {
                    configure(basic, targetSurface, null, 0)
                    start()
                }
            } catch (t2: Throwable) {
                onLog("ERROR: MediaCodec failed for $mime ${width}x${height}: ${t2.message}")
                null
            }
        }
    }

    private fun releasePrewarmedCodec() {
        val stale = synchronized(prewarmLock) {
            prewarmGen++
            val c = prewarmedCodec
            prewarmedCodec = null
            prewarmedCodecId = -1
            prewarmedWidth = 0
            prewarmedHeight = 0
            prewarmedSurface = null
            c
        }
        if (stale != null) {
            try { stale.stop() } catch (_: Throwable) {}
            try { stale.release() } catch (_: Throwable) {}
        }
    }

    private fun prewarmMediaCodecAsync(codecId: Int, width: Int, height: Int) {
        releasePrewarmedCodec()
        val myGen = synchronized(prewarmLock) { prewarmGen }
        val targetSurface = surface
        if (targetSurface == null || !targetSurface.isValid) return
        val (mime, label) = codecMimeAndLabel(codecId)
        thread(name = "aether-codec-prewarm") {
            val t0 = System.currentTimeMillis()
            val built = createConfiguredCodec(mime, width, height, targetSurface) ?: return@thread
            val kept = synchronized(prewarmLock) {
                if (myGen == prewarmGen && !userDisconnected && surface === targetSurface && targetSurface.isValid) {
                    prewarmedCodec = built
                    prewarmedCodecId = codecId
                    prewarmedWidth = width
                    prewarmedHeight = height
                    prewarmedSurface = targetSurface
                    true
                } else {
                    false
                }
            }
            if (kept) {
                onLog("[PERF] MediaCodec prewarmed=$label ${width}x${height} in ${System.currentTimeMillis() - t0}ms")
            } else {
                try { built.stop() } catch (_: Throwable) {}
                try { built.release() } catch (_: Throwable) {}
            }
        }
    }

    override fun onNegotiated(codecId: Int, width: Int, height: Int) {
        activeCodecId = codecId
        dropUntilIdr = false
        runOnUiThread {
            currentRttMs = -1f
            currentVideoMs = -1f
            currentJitterMs = 0f
            currentLossPct = 0f
            currentBitrateKbps = 0
            latencyHistory = emptyList()
            videoLatencyHistory = emptyList()
            lossHistory = emptyList()
        }
        val (mime, label) = codecMimeAndLabel(codecId)
        activeCodecLabel = label
        firstInputLogged = false
        firstRenderLogged = false
        nullCodecLogged = false
        val targetSurface = surface
        if (targetSurface == null || !targetSurface.isValid) {
            onLog("ERROR: Surface is null or invalid in onNegotiated")
            return
        }
        stopOutputThread()
        stopAudioThread()
        codec?.release()
        val warm = synchronized(prewarmLock) {
            prewarmGen++
            val c = prewarmedCodec
            val match = c != null
                && prewarmedCodecId == codecId
                && prewarmedWidth == width
                && prewarmedHeight == height
                && prewarmedSurface === targetSurface
            prewarmedCodec = null
            prewarmedCodecId = -1
            prewarmedWidth = 0
            prewarmedHeight = 0
            prewarmedSurface = null
            if (match) c else {
                if (c != null) {
                    try { c.stop() } catch (_: Throwable) {}
                    try { c.release() } catch (_: Throwable) {}
                }
                null
            }
        }
        codec = warm ?: createConfiguredCodec(mime, width, height, targetSurface)
        codec?.let { startOutputThread(it) }
        onLog(
            if (warm != null) {
                "[PERF] MediaCodec reused WARM=$label ${width}x${height} (0ms)"
            } else {
                "MediaCodec ready=$label ${width}x${height}"
            }
        )
        runOnUiThread {
            reconnectAttempt = 0
            reconnectFailed = false
            if (handshakeStage < 2) handshakeStage = 2
        }
    }

    override fun onVideoFrame(nalData: ByteArray) {
        if (!decodeQueue.offer(nalData)) {
            decodeQueue.poll()
            decodeQueue.offer(nalData)
            if (!dropUntilIdr) {
                dropUntilIdrSinceMs = System.currentTimeMillis()
            }
            dropUntilIdr = true
            AetherNative.nativeRequestIdr()
        }
    }

    override fun onAudioFrame(opusData: ByteArray, sampleRate: Int) {
        if (userDisconnected || isFinishing) return
        val safeRate = if (sampleRate in 8000..96000) sampleRate else 48_000
        if (!audioRunning || audioSampleRate != safeRate || audioThread?.isAlive != true) {
            startAudioThread(safeRate)
        }
        if (!audioQueue.offer(opusData)) {
            audioQueue.poll()
            audioQueue.offer(opusData)
        }
    }

    private fun stopAudioThread() {
        audioRunning = false
        val t = audioThread
        audioThread = null
        t?.interrupt()
        audioQueue.clear()
        try {
            t?.join(400L)
        } catch (_: InterruptedException) {
        }
    }

    private fun toggleMic() {
        if (micRunning || micEnabledState) {
            stopMicThread()
            return
        }
        val granted = ContextCompat.checkSelfPermission(
            this,
            Manifest.permission.RECORD_AUDIO
        ) == PackageManager.PERMISSION_GRANTED
        if (!granted) {
            ActivityCompat.requestPermissions(
                this,
                arrayOf(Manifest.permission.RECORD_AUDIO),
                micReqCode
            )
            return
        }
        startMicThread()
    }

    @Deprecated("Deprecated in Java")
    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<String>,
        grantResults: IntArray
    ) {
        @Suppress("DEPRECATION")
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        if (requestCode == micReqCode) {
            if (grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED) {
                startMicThread()
            } else {
                onLog("Chưa được cấp quyền micro")
                Toast.makeText(this, "Cần cấp quyền Micro để truyền giọng nói", Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun stopMicThread() {
        micRunning = false
        val t = micThread
        micThread = null
        t?.interrupt()
        try {
            t?.join(400L)
        } catch (_: InterruptedException) {
        }
        runOnUiThread {
            micEnabledState = false
        }
    }

    private fun startMicThread() {
        stopMicThread()
        micRunning = true
        micEnabledState = true
        micThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            val sampleRate = 16_000
            val channelConfig = AudioFormat.CHANNEL_IN_MONO
            val encoding = AudioFormat.ENCODING_PCM_16BIT
            val chunkBytes = 640 // 320 samples * 2 bytes = 20ms @ 16kHz mono
            val minBuf = AudioRecord.getMinBufferSize(sampleRate, channelConfig, encoding)
            if (minBuf <= 0) {
                onLog("Không khởi tạo được bộ đệm micro (minBuf=$minBuf)")
                micRunning = false
                runOnUiThread { micEnabledState = false }
                return@Thread
            }
            val bufSize = maxOf(minBuf, chunkBytes * 4)
            var recorder: AudioRecord? = null
            try {
                recorder = AudioRecord(
                    MediaRecorder.AudioSource.VOICE_COMMUNICATION,
                    sampleRate,
                    channelConfig,
                    encoding,
                    bufSize
                )
                if (recorder.state != AudioRecord.STATE_INITIALIZED) {
                    onLog("AudioRecord không sẵn sàng (state=${recorder.state})")
                    return@Thread
                }
                recorder.startRecording()
                onLog("Mic đã bật (16kHz mono PCM, 20ms/gói)")
                val readBuf = ByteArray(chunkBytes)
                while (micRunning && !userDisconnected && !isFinishing) {
                    val n = recorder.read(readBuf, 0, readBuf.size)
                    if (n == readBuf.size) {
                        AetherNative.nativeSendMicPcm(readBuf, sampleRate, 1)
                    } else if (n > 0) {
                        AetherNative.nativeSendMicPcm(readBuf.copyOf(n), sampleRate, 1)
                    } else if (n < 0) {
                        onLog("AudioRecord read lỗi=$n")
                        break
                    }
                }
            } catch (t: Throwable) {
                onLog("Mic lỗi: ${t.message}")
            } finally {
                try {
                    recorder?.stop()
                } catch (_: Throwable) {
                }
                try {
                    recorder?.release()
                } catch (_: Throwable) {
                }
                micRunning = false
                runOnUiThread { micEnabledState = false }
                onLog("Mic đã tắt")
            }
        }, "aether-mic-capture").apply {
            isDaemon = true
            start()
        }
    }

    private fun startAudioThread(sampleRate: Int) {
        stopAudioThread()
        audioSampleRate = sampleRate
        audioRunning = true
        audioThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            var track: AudioTrack? = null
            var dec: MediaCodec? = null
            try {
                val minBuf = AudioTrack.getMinBufferSize(
                    sampleRate,
                    AudioFormat.CHANNEL_OUT_STEREO,
                    AudioFormat.ENCODING_PCM_16BIT
                ).coerceAtLeast(1920)
                val trackBuilder = AudioTrack.Builder()
                    .setAudioAttributes(
                        AudioAttributes.Builder()
                            .setUsage(AudioAttributes.USAGE_GAME)
                            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                            .build()
                    )
                    .setAudioFormat(
                        AudioFormat.Builder()
                            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                            .setSampleRate(sampleRate)
                            .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                            .build()
                    )
                    .setTransferMode(AudioTrack.MODE_STREAM)
                    .setBufferSizeInBytes(minBuf)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    trackBuilder.setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                }
                track = trackBuilder.build()
                // Sweet spot for smooth low-latency playback without underrun: 30ms (1440 frames @ 48kHz)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                    val targetFrames = ((sampleRate / 100) * 3).coerceAtLeast(960) // 30ms
                    val res = track.setBufferSizeInFrames(targetFrames)
                    if (res < 0) {
                        track.setBufferSizeInFrames((sampleRate / 100) * 4) // 40ms fallback
                    }
                }
                track.play()

                val opusHead = ByteBuffer.allocate(19).order(ByteOrder.LITTLE_ENDIAN).apply {
                    put("OpusHead".toByteArray(Charsets.US_ASCII))
                    put(1.toByte())
                    put(2.toByte())
                    putShort(0.toShort())
                    putInt(sampleRate)
                    putShort(0.toShort())
                    put(0.toByte())
                    flip()
                }
                val csd1 = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(0L).apply { flip() }
                val csd2 = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(0L).apply { flip() }
                val fmt = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, sampleRate, 2).apply {
                    setInteger(MediaFormat.KEY_PRIORITY, 0)
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                        setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                    }
                    setByteBuffer("csd-0", opusHead)
                    setByteBuffer("csd-1", csd1)
                    setByteBuffer("csd-2", csd2)
                }
                dec = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS).apply {
                    configure(fmt, null, null, 0)
                    start()
                }
                // Discard stale packets queued during warmup so audio never lags behind video
                while (audioQueue.size > 1) {
                    audioQueue.poll()
                }
                val activeFrames = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                    track.bufferSizeInFrames
                } else {
                    minBuf / 4
                }
                val activeMs = (activeFrames * 1000.0) / sampleRate
                onLog(
                    String.format(
                        "AudioTrack + Opus ready (%dHz stereo, minBuf=%dB, active=%d frames / %.1fms)",
                        sampleRate, minBuf, activeFrames, activeMs
                    )
                )

                val info = MediaCodec.BufferInfo()
                var ptsUs = 0L
                while (audioRunning && !userDisconnected && !isFinishing) {
                    val pkt = try {
                        audioQueue.take()
                    } catch (_: InterruptedException) {
                        break
                    }
                    if (!audioRunning) break
                    val inIdx = dec.dequeueInputBuffer(5_000L)
                    if (inIdx >= 0) {
                        val inBuf = dec.getInputBuffer(inIdx)
                        if (inBuf != null) {
                            inBuf.clear()
                            val n = minOf(pkt.size, inBuf.remaining())
                            inBuf.put(pkt, 0, n)
                            dec.queueInputBuffer(inIdx, 0, n, ptsUs, 0)
                            ptsUs += 5_000L
                        }
                    }
                    while (audioRunning) {
                        val outIdx = dec.dequeueOutputBuffer(info, 0L)
                        if (outIdx >= 0) {
                            val outBuf = dec.getOutputBuffer(outIdx)
                            if (outBuf != null && info.size > 0) {
                                outBuf.position(info.offset)
                                outBuf.limit(info.offset + info.size)
                                track.write(outBuf, info.size, AudioTrack.WRITE_BLOCKING)
                            }
                            dec.releaseOutputBuffer(outIdx, false)
                        } else {
                            break
                        }
                    }
                }
            } catch (t: Throwable) {
                onLog("Audio playback error: ${t.message}")
            } finally {
                try { dec?.stop() } catch (_: Throwable) {}
                try { dec?.release() } catch (_: Throwable) {}
                try { track?.stop() } catch (_: Throwable) {}
                try { track?.release() } catch (_: Throwable) {}
                audioRunning = false
            }
        }, "AetherAudio").apply { start() }
    }

    override fun onRumble(largeMotor: Int, smallMotor: Int) {
        val vib = vibrator ?: return
        if (!vib.hasVibrator()) return
        val strength = maxOf(largeMotor, smallMotor).coerceIn(0, 255)
        if (strength <= 0) {
            vib.cancel()
        } else {
            val amp = strength.coerceIn(1, 255)
            // Smooth continuous vibration pulse (re-triggered by host rumble updates or cancelled on 0)
            vib.vibrate(VibrationEffect.createOneShot(1200L, amp))
        }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        onLog("SurfaceChanged: ${width}x${height} fmt=$format")
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        onLog("SurfaceDestroyed (finishing=$isFinishing)")
        userDisconnected = true
        sessionStarted = false
        decodeRunning = false
        decodeThread?.interrupt()
        decodeThread = null
        decodeQueue.clear()
        stopOutputThread()
        stopAudioThread()
        stopMicThread()
        surface = null
        vibrator?.cancel()
        mainHandler.removeCallbacksAndMessages(null)
        AetherNative.nativeStopSession()
        releasePrewarmedCodec()
        try { codec?.stop() } catch (_: Throwable) {}
        try { codec?.release() } catch (_: Throwable) {}
        codec = null
    }

    override fun onDestroy() {
        stopMicThread()
        networkCallback?.let { cb ->
            try {
                connectivityManager?.unregisterNetworkCallback(cb)
            } catch (_: Throwable) {
            }
        }
        networkCallback = null
        super.onDestroy()
    }

    private fun applyVideoAspectRatio(fmt: MediaFormat) {
        val rawW = if (fmt.containsKey("crop-right") && fmt.containsKey("crop-left")) {
            fmt.getInteger("crop-right") - fmt.getInteger("crop-left") + 1
        } else if (fmt.containsKey(MediaFormat.KEY_WIDTH)) {
            fmt.getInteger(MediaFormat.KEY_WIDTH)
        } else 0
        val rawH = if (fmt.containsKey("crop-bottom") && fmt.containsKey("crop-top")) {
            fmt.getInteger("crop-bottom") - fmt.getInteger("crop-top") + 1
        } else if (fmt.containsKey(MediaFormat.KEY_HEIGHT)) {
            fmt.getInteger(MediaFormat.KEY_HEIGHT)
        } else 0
        if (rawW <= 0 || rawH <= 0) return

        runOnUiThread {
            val cw = if (rootLayout.width > 0) rootLayout.width else resources.displayMetrics.widthPixels
            val ch = if (rootLayout.height > 0) rootLayout.height else resources.displayMetrics.heightPixels
            if (cw <= 0 || ch <= 0) return@runOnUiThread
            val scale = minOf(cw.toFloat() / rawW.toFloat(), ch.toFloat() / rawH.toFloat())
            val dstW = (rawW * scale).toInt().coerceAtLeast(1)
            val dstH = (rawH * scale).toInt().coerceAtLeast(1)
            surfaceView.layoutParams = FrameLayout.LayoutParams(dstW, dstH, Gravity.CENTER)
            gamepadView.setVideoBounds((cw - dstW) / 2f, (ch - dstH) / 2f, dstW.toFloat(), dstH.toFloat())
        }
    }

    private fun stopOutputThread() {
        outputRunning = false
        val t = outputThread
        outputThread = null
        t?.interrupt()
        try {
            t?.join(400L)
        } catch (_: InterruptedException) {
        }
    }

    private fun startOutputThread(dec: MediaCodec) {
        stopOutputThread()
        stopAudioThread()
        outputRunning = true
        renderedFrames.set(0)
        val framePeriodNs = 1_000_000_000L / streamConfigState.fps.coerceIn(30, 240).toLong()
        outputThread = Thread({
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY)
            val info = MediaCodec.BufferInfo()
            var lastPresentNs = 0L
            var fpsWindowStartNs = System.nanoTime()
            while (outputRunning && !userDisconnected && !isFinishing) {
                try {
                    val outIdx = dec.dequeueOutputBuffer(info, 10_000L)
                    when {
                        outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                            applyVideoAspectRatio(dec.outputFormat)
                        }
                        outIdx >= 0 -> {
                            val nowNs = System.nanoTime()
                            val nextPresentNs = if (lastPresentNs == 0L || nowNs - lastPresentNs > framePeriodNs * 2L) {
                                nowNs
                            } else {
                                (lastPresentNs + framePeriodNs).coerceIn(nowNs, nowNs + framePeriodNs * 2L)
                            }
                            lastPresentNs = nextPresentNs

                            val count = renderedFrames.incrementAndGet()
                            val elapsedNs = nowNs - fpsWindowStartNs
                            if (elapsedNs >= 1_000_000_000L) {
                                renderedFrames.addAndGet(-count)
                                fpsWindowStartNs = nowNs
                                val exactFps = kotlin.math.round(count * 1_000_000_000.0 / elapsedNs).toInt()
                                runOnUiThread { liveFpsState = exactFps }
                            }

                            if (!firstRenderLogged) {
                                firstRenderLogged = true
                                onLog("First frame RENDERED to Surface (waiting 3s blur sync)")
                                runOnUiThread {
                                    handshakeStage = 2
                                    val wasApplying = applyingSettings
                                    val delayMs = if (wasApplying) 1200L else 3000L
                                    mainHandler.postDelayed({
                                        if (!userDisconnected && !isFinishing) {
                                            applyingSettings = false
                                            handshakeStage = 3
                                            if (!wasApplying) {
                                                gestureHintVisible = true
                                                mainHandler.postDelayed({ gestureHintVisible = false }, 3200L)
                                            }
                                        }
                                    }, delayMs)
                                }
                            }
                            dec.releaseOutputBuffer(outIdx, nextPresentNs)
                        }
                    }
                } catch (_: IllegalStateException) {
                    break
                } catch (_: Throwable) {
                }
            }
        }, "AetherVideoOutput").apply { start() }
    }

    private fun isKeyframeData(codecId: Int, data: ByteArray): Boolean {
        if (codecId == 0) {
            // AV1 Low-Overhead Bitstream OBUs: look for OBU_SEQUENCE_HEADER (type 1)
            var pos = 0
            for (i in 0 until 6) {
                if (pos >= data.size) break
                val hdr = data[pos].toInt() and 0xFF
                pos++
                val obuType = (hdr ushr 3) and 0x0F
                if (obuType == 1) return true
                val hasExt = (hdr and 0x04) != 0
                val hasSize = (hdr and 0x02) != 0
                if (hasExt) pos++
                if (!hasSize) break
                var sz = 0
                var shift = 0
                var ok = false
                while (pos < data.size && shift < 28) {
                    val b = data[pos].toInt() and 0xFF
                    pos++
                    sz = sz or ((b and 0x7F) shl shift)
                    if ((b and 0x80) == 0) {
                        ok = true
                        break
                    }
                    shift += 7
                }
                if (!ok) break
                pos += sz
            }
            return false
        }
        // H.264 / HEVC Annex-B
        var i = 0
        while (i + 3 < data.size) {
            val scLen = when {
                data[i] == 0.toByte() && data[i + 1] == 0.toByte() && data[i + 2] == 1.toByte() -> 3
                i + 4 < data.size && data[i] == 0.toByte() && data[i + 1] == 0.toByte() &&
                    data[i + 2] == 0.toByte() && data[i + 3] == 1.toByte() -> 4
                else -> {
                    i++
                    continue
                }
            }
            val hdrIdx = i + scLen
            if (hdrIdx >= data.size) break
            val b = data[hdrIdx].toInt() and 0xFF
            if (codecId == 1) {
                val nalType = (b ushr 1) and 0x3F
                if (nalType == 19 || nalType == 20 || nalType == 21 || nalType == 32) return true
            } else {
                val nalType = b and 0x1F
                if (nalType == 5 || nalType == 7) return true
            }
            i = hdrIdx + 1
        }
        return false
    }

    fun submitVideoFrame(nalData: ByteArray) {
        val dec = codec
        if (dec == null) {
            if (!nullCodecLogged) {
                nullCodecLogged = true
                onLog("ERROR: submitVideoFrame called but MediaCodec is null")
            }
            return
        }
        val isIdr = isKeyframeData(activeCodecId, nalData)
        if (dropUntilIdr) {
            if (!isIdr) {
                val nowMs = System.currentTimeMillis()
                if (nowMs - dropUntilIdrSinceMs >= 1_200L) {
                    dropUntilIdrSinceMs = nowMs
                    AetherNative.nativeRequestIdr()
                }
                return
            }
            dropUntilIdr = false
        }
        try {
            val inIdx = dec.dequeueInputBuffer(8_000)
            if (inIdx >= 0) {
                val buf = dec.getInputBuffer(inIdx) ?: return
                buf.clear()
                buf.put(nalData)
                val flags = if (isIdr) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0
                dec.queueInputBuffer(inIdx, 0, nalData.size, System.nanoTime() / 1000L, flags)
                if (!firstInputLogged) {
                    firstInputLogged = true
                    onLog("First frame -> MediaCodec (${nalData.size}B)")
                }
            } else {
                inputDropCount++
            }
        } catch (t: Throwable) {
            onLog("MediaCodec submit error: ${t.message}")
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val code = event.keyCode
        if (code == KeyEvent.KEYCODE_VOLUME_UP ||
            code == KeyEvent.KEYCODE_VOLUME_DOWN ||
            code == KeyEvent.KEYCODE_POWER
        ) {
            val down = event.action == KeyEvent.ACTION_DOWN
            if (code == KeyEvent.KEYCODE_VOLUME_UP) volUpHeld = down
            if (code == KeyEvent.KEYCODE_VOLUME_DOWN) volDownHeld = down
            if (code == KeyEvent.KEYCODE_POWER) powerHeld = down

            val comboActive = (volUpHeld && powerHeld) || (volUpHeld && volDownHeld)
            if (comboActive) {
                if (!menuComboTriggered) {
                    menuComboTriggered = true
                    toggleQuickMenu()
                }
                return true
            } else {
                menuComboTriggered = false
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onGenericMotionEvent(event: MotionEvent): Boolean {
        if ((event.source and InputDevice.SOURCE_JOYSTICK) == InputDevice.SOURCE_JOYSTICK) {
            val lx = (event.getAxisValue(MotionEvent.AXIS_X) * 32767f).toInt().coerceIn(-32768, 32767)
            val ly = (-event.getAxisValue(MotionEvent.AXIS_Y) * 32767f).toInt().coerceIn(-32768, 32767)
            val rx = (event.getAxisValue(MotionEvent.AXIS_Z) * 32767f).toInt().coerceIn(-32768, 32767)
            val ry = (-event.getAxisValue(MotionEvent.AXIS_RZ) * 32767f).toInt().coerceIn(-32768, 32767)
            val lt = (event.getAxisValue(MotionEvent.AXIS_LTRIGGER) * 255f).toInt().coerceIn(0, 255)
            val rt = (event.getAxisValue(MotionEvent.AXIS_RTRIGGER) * 255f).toInt().coerceIn(0, 255)
            AetherNative.nativeSendGamepad(0, lt, rt, lx, ly, rx, ry)
            return true
        }
        return super.onGenericMotionEvent(event)
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if ((event.source and InputDevice.SOURCE_GAMEPAD) == InputDevice.SOURCE_GAMEPAD) {
            return true
        }
        return super.onKeyDown(keyCode, event)
    }
}
