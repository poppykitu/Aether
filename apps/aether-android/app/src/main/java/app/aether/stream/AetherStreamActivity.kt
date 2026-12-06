package app.aether.stream

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.media.MediaCodec
import android.media.MediaFormat
import android.os.Build
import android.os.Bundle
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
import android.widget.Button
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import kotlin.concurrent.thread

/**
 * Zero-copy native Android streaming viewport:
 * MediaCodec (KEY_LOW_LATENCY=1) -> SurfaceView + Immersive Fullscreen + HUD + Virtual Gamepad.
 */
class AetherStreamActivity : Activity(), SurfaceHolder.Callback, AetherNative.FrameCallback {
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private lateinit var rootLayout: FrameLayout
    private lateinit var surfaceView: SurfaceView
    private lateinit var gamepadView: VirtualGamepadView
    private lateinit var hudText: TextView
    private lateinit var quickMenuPanel: LinearLayout
    private lateinit var logPanel: LinearLayout
    private lateinit var logText: TextView
    private val logLines = StringBuilder()
    private var sessionStarted = false

    private var frameCount = 0
    private var renderedCount = 0
    private var lastHudMs = System.currentTimeMillis()
    private var activeCodecLabel = "Negotiating..."
    private var firstInputLogged = false
    private var firstRenderLogged = false
    private var nullCodecLogged = false
    private var inputDropCount = 0
    private var touchLogCount = 0

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

        val showGamepad = intent.getBooleanExtra("show_gamepad", true)
        val showHud = intent.getBooleanExtra("show_hud", true)

        rootLayout = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
        }
        val root = rootLayout
        surfaceView = SurfaceView(this).apply {
            holder.addCallback(this@AetherStreamActivity)
        }
        root.addView(surfaceView, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT,
            Gravity.CENTER
        ))

        gamepadView = VirtualGamepadView(this).apply {
            showControls = showGamepad
            onGamepadState = { btn, lt, rt, lx, ly, rx, ry ->
                AetherNative.nativeSendGamepad(btn, lt, rt, lx, ly, rx, ry)
            }
            onTouchMouse = { dx, dy ->
                AetherNative.nativeSendMouseRel(dx, dy)
            }
            onTouchMouseAbs = { xn, yn ->
                AetherNative.nativeSendMouseAbs(xn, yn)
            }
            onTouchMouseBtn = { btn, pressed ->
                touchLogCount++
                if (touchLogCount <= 10 || touchLogCount % 50 == 0) {
                    Log.i("AetherStream", "TouchMouseBtn btn=$btn pressed=$pressed count=$touchLogCount")
                }
                AetherNative.nativeSendMouseBtn(btn, pressed)
            }
            onTouchScreen = { pid, xn, yn, phase ->
                touchLogCount++
                if (touchLogCount <= 5 || touchLogCount % 100 == 0) {
                    Log.i("AetherStream", "TouchScreen pid=$pid phase=$phase count=$touchLogCount")
                }
                AetherNative.nativeSendTouch(pid, xn, yn, phase)
            }
        }
        root.addView(gamepadView)

        // Top-left Stats HUD
        hudText = TextView(this).apply {
            text = "Aether · Connecting..."
            textSize = 12f
            setTextColor(Color.WHITE)
            setPadding(18, 10, 18, 10)
            background = GradientDrawable().apply {
                setColor(Color.argb(150, 11, 14, 20))
                cornerRadius = 16f
            }
            visibility = if (showHud) View.VISIBLE else View.GONE
        }
        val hudLp = FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.WRAP_CONTENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.START
        ).apply { setMargins(24, 20, 0, 0) }
        root.addView(hudText, hudLp)

        // Quick Menu Overlay (opened via Back / Edge-swipe gesture)
        fun makeMenuBtn(label: String, bgHex: String, onClick: (Button) -> Unit): Button {
            return Button(this).apply {
                text = label
                textSize = 13f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(Color.WHITE)
                setPadding(28, 18, 28, 18)
                background = GradientDrawable().apply {
                    setColor(Color.parseColor(bgHex))
                    cornerRadius = 16f
                }
                val lp = LinearLayout.LayoutParams(
                    LinearLayout.LayoutParams.MATCH_PARENT,
                    LinearLayout.LayoutParams.WRAP_CONTENT
                )
                lp.bottomMargin = 12
                layoutParams = lp
                setOnClickListener { onClick(this) }
            }
        }

        quickMenuPanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(36, 30, 36, 22)
            background = GradientDrawable().apply {
                setColor(Color.argb(235, 14, 18, 28))
                cornerRadius = 24f
                setStroke(2, Color.parseColor("#2E3A54"))
            }
            visibility = View.GONE

            addView(TextView(this@AetherStreamActivity).apply {
                text = "Aether Menu"
                textSize = 17f
                typeface = Typeface.DEFAULT_BOLD
                setTextColor(Color.WHITE)
                gravity = Gravity.CENTER
                setPadding(0, 0, 0, 18)
            })

            addView(makeMenuBtn("Input: Touchscreen (Windows)", "#1C2333") { btn ->
                val next = !gamepadView.touchScreenMode
                gamepadView.touchScreenMode = next
                btn.text = if (next) "Input: Touchscreen (Windows)" else "Input: Mouse Cursor"
                Log.i("AetherStream", "TouchScreenMode=$next")
            })

            addView(makeMenuBtn(if (showGamepad) "Gamepad: ON" else "Gamepad: OFF", "#1C2333") { btn ->
                val next = !gamepadView.showControls
                gamepadView.showControls = next
                gamepadView.invalidate()
                btn.text = if (next) "Gamepad: ON" else "Gamepad: OFF"
                Log.i("AetherStream", "Pad overlay toggled: $next")
            })

            addView(makeMenuBtn(if (showHud) "HUD: ON" else "HUD: OFF", "#1C2333") { btn ->
                val next = hudText.visibility != View.VISIBLE
                hudText.visibility = if (next) View.VISIBLE else View.GONE
                btn.text = if (next) "HUD: ON" else "HUD: OFF"
            })

            addView(makeMenuBtn("Logs", "#1C2333") {
                logPanel.visibility = if (logPanel.visibility == View.VISIBLE) View.GONE else View.VISIBLE
                quickMenuPanel.visibility = View.GONE
            })

            addView(makeMenuBtn("Ngắt kết nối (Disconnect)", "#C83737") {
                finish()
            })

            addView(makeMenuBtn("Tiếp tục (Resume)", "#4F8CFF") {
                quickMenuPanel.visibility = View.GONE
            })
        }
        val menuLp = FrameLayout.LayoutParams(
            520,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.CENTER
        )
        root.addView(quickMenuPanel, menuLp)

        // Collapsible Live Log Overlay (auto-shows on error)
        logText = TextView(this).apply {
            text = "Waiting for session..."
            textSize = 11f
            typeface = Typeface.MONOSPACE
            setTextColor(Color.parseColor("#E6EDF3"))
        }
        val copyBtn = Button(this).apply {
            text = "Copy Log"
            textSize = 11f
            setTextColor(Color.WHITE)
            background = GradientDrawable().apply {
                setColor(Color.parseColor("#4F8CFF"))
                cornerRadius = 12f
            }
            setOnClickListener {
                val cm = getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                cm.setPrimaryClip(ClipData.newPlainText("Aether Log", logLines.toString()))
                Toast.makeText(this@AetherStreamActivity, "Copied log to clipboard", Toast.LENGTH_SHORT).show()
            }
        }
        val logScroll = ScrollView(this).apply {
            addView(logText)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
        }
        logPanel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(24, 20, 24, 20)
            background = GradientDrawable().apply {
                setColor(Color.argb(225, 11, 14, 20))
                cornerRadius = 18f
                setStroke(2, Color.parseColor("#232B3D"))
            }
            visibility = View.GONE
            addView(logScroll)
            addView(copyBtn)
        }
        val logLp = FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            420,
            Gravity.BOTTOM
        ).apply { setMargins(24, 0, 24, 24) }
        root.addView(logPanel, logLp)

        setContentView(root)
        enableImmersiveFullscreen()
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

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        if (logPanel.visibility == View.VISIBLE) {
            logPanel.visibility = View.GONE
        } else {
            quickMenuPanel.visibility = if (quickMenuPanel.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        surface = holder.surface
        if (sessionStarted) return
        sessionStarted = true

        val directIp = intent.getStringExtra("direct_ip") ?: ""
        val signalUrl = intent.getStringExtra("signal_url") ?: "ws://35.211.102.215:8443/ws"
        val stunAddr = intent.getStringExtra("stun_addr") ?: "35.211.102.215:3478"
        val googleToken = intent.getStringExtra("google_token") ?: "dev:owner"
        val targetId = intent.getStringExtra("target_id") ?: "aether-win-host"
        val inviteCode = intent.getStringExtra("invite_code") ?: ""
        val maxFps = intent.getIntExtra("max_fps", 120)
        val useVdd = intent.getBooleanExtra("use_vdd", true)
        val codecPref = intent.getIntExtra("codec_pref", 0) // 0=Auto, 1=HEVC, 2=H264, 3=AV1

        val hw = HardwareDecoderProbe.probe()
        val allowAv1 = hw.hasAv1 && (codecPref == 3)
        val allowHevc = hw.hasHevc && (codecPref == 0 || codecPref == 1)
        val allowH264 = hw.hasH264 && (codecPref == 0 || codecPref == 2 || (!allowAv1 && !allowHevc))
        val dm = resources.displayMetrics
        val vddW = intent.getIntExtra("vdd_width", dm.widthPixels).coerceAtLeast(1280)
        val vddH = intent.getIntExtra("vdd_height", dm.heightPixels).coerceAtLeast(720)
        val capsJson = AetherNative.buildCapabilitiesJson(
            allowAv1, allowHevc, allowH264, hw.supports10Bit, false,
            vddW, vddH, maxFps, useVdd
        )
        onLog("SurfaceCreated valid=${holder.surface.isValid} display=${dm.widthPixels}x${dm.heightPixels} vdd=$useVdd(${vddW}x${vddH}) directIp='$directIp' target='$targetId'")

        thread(name = "aether-stream") {
            val ok = AetherNative.nativeStartSession(
                directIp, signalUrl, stunAddr, googleToken, targetId, inviteCode, capsJson, this
            )
            if (!ok) {
                runOnUiThread {
                    hudText.text = "Disconnected / Host unreachable"
                    logPanel.visibility = View.VISIBLE
                }
            }
        }
    }

    override fun onLog(msg: String) {
        Log.i("AetherStream", msg)
        logLines.append(msg).append('\n')
        runOnUiThread {
            logText.text = logLines.toString()
        }
    }

    override fun onNegotiated(codecId: Int, width: Int, height: Int) {
        val (mime, label) = when (codecId) {
            0 -> MediaFormat.MIMETYPE_VIDEO_AV1 to "AV1"
            1 -> MediaFormat.MIMETYPE_VIDEO_HEVC to "HEVC"
            else -> MediaFormat.MIMETYPE_VIDEO_AVC to "H.264"
        }
        activeCodecLabel = label
        firstInputLogged = false
        firstRenderLogged = false
        nullCodecLogged = false
        val targetSurface = surface
        if (targetSurface == null || !targetSurface.isValid) {
            onLog("ERROR: Surface is null or invalid in onNegotiated (surface=$targetSurface)")
            return
        }
        codec?.release()
        var usedLowLatency = true
        codec = try {
            val maxFps = intent.getIntExtra("max_fps", 120)
            val format = MediaFormat.createVideoFormat(mime, width, height).apply {
                setInteger(MediaFormat.KEY_PRIORITY, 0)
                setInteger(MediaFormat.KEY_OPERATING_RATE, maxFps)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
                }
                setInteger("vendor.qti-ext-dec-low-latency.enable", 1)
                setInteger("vendor.mtk.ext.vdec.low-latency", 1)
            }
            MediaCodec.createDecoderByType(mime).apply {
                configure(format, targetSurface, null, 0)
                start()
            }
        } catch (t: Throwable) {
            usedLowLatency = false
            onLog("MediaCodec low-latency init failed (${t.message}), retrying basic format...")
            try {
                val basic = MediaFormat.createVideoFormat(mime, width, height)
                MediaCodec.createDecoderByType(mime).apply {
                    configure(basic, targetSurface, null, 0)
                    start()
                }
            } catch (t2: Throwable) {
                onLog("ERROR: MediaCodec failed for $mime ${width}x${height}: ${t2.message}")
                null
            }
        }
        val decName = codec?.name ?: "null"
        onLog("MediaCodec ready=$label name=$decName lowLat=$usedLowLatency ${width}x${height} surfValid=${targetSurface.isValid}")
        runOnUiThread { hudText.text = "Aether · $label · Connected" }
    }

    override fun onVideoFrame(nalData: ByteArray) {
        submitVideoFrame(nalData)
        frameCount++
        val now = System.currentTimeMillis()
        if (now - lastHudMs >= 1000L) {
            val fps = frameCount
            val rfps = renderedCount
            frameCount = 0
            renderedCount = 0
            lastHudMs = now
            Log.i("AetherStream", "Codec 1s: inFps=$fps, outRendered=$rfps, inputDrops=$inputDropCount, lastBytes=${nalData.size}")
            runOnUiThread { hudText.text = "Aether · $activeCodecLabel · $rfps FPS" }
        }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        onLog("SurfaceChanged: ${width}x${height} fmt=$format")
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        onLog("SurfaceDestroyed")
        surface = null
        AetherNative.nativeStopSession()
        codec?.stop()
        codec?.release()
        codec = null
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
            onLog("Video aspect fitted: src=${rawW}x${rawH} -> view=${dstW}x${dstH} in ${cw}x${ch}")
        }
    }

    private fun drainOutputBuffers(dec: MediaCodec) {
        val info = MediaCodec.BufferInfo()
        var outIdx = dec.dequeueOutputBuffer(info, 0)
        while (outIdx >= 0 || outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
            if (outIdx == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                val fmt = dec.outputFormat
                onLog("MediaCodec outputFormat=$fmt")
                applyVideoAspectRatio(fmt)
            } else if (outIdx >= 0) {
                renderedCount++
                if (!firstRenderLogged) {
                    firstRenderLogged = true
                    onLog("First frame RENDERED to Surface! size=${info.size} flags=${info.flags}")
                }
                dec.releaseOutputBuffer(outIdx, true)
            }
            outIdx = dec.dequeueOutputBuffer(info, 0)
        }
    }

    fun submitVideoFrame(nalData: ByteArray) {
        val dec = codec
        if (dec == null) {
            if (!nullCodecLogged) {
                nullCodecLogged = true
                onLog("ERROR: submitVideoFrame called but MediaCodec is null (size=${nalData.size})")
            }
            return
        }
        try {
            drainOutputBuffers(dec)
            var inIdx = dec.dequeueInputBuffer(16_000)
            if (inIdx < 0) {
                drainOutputBuffers(dec)
                inIdx = dec.dequeueInputBuffer(16_000)
            }
            if (inIdx >= 0) {
                val buf = dec.getInputBuffer(inIdx) ?: return
                buf.clear()
                buf.put(nalData)
                dec.queueInputBuffer(inIdx, 0, nalData.size, System.nanoTime() / 1000L, 0)
                if (!firstInputLogged) {
                    firstInputLogged = true
                    val head = nalData.take(12).joinToString(" ") { "%02x".format(it) }
                    onLog("First frame -> MediaCodec: ${nalData.size}B head=[$head]")
                }
            } else {
                inputDropCount++
                AetherNative.nativeRequestIdr()
                if (inputDropCount <= 5 || inputDropCount % 20 == 0) {
                    onLog("WARN: MediaCodec dequeueInputBuffer=$inIdx (drops=$inputDropCount) -> requesting IDR")
                }
            }
            drainOutputBuffers(dec)
        } catch (t: Throwable) {
            onLog("MediaCodec submit error: ${t.message}")
        }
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
