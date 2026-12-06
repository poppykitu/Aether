package app.aether.stream

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.view.Gravity
import android.view.Window
import android.widget.Button
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.Spinner
import android.widget.ArrayAdapter
import android.widget.TextView
import org.json.JSONArray
import kotlin.concurrent.thread

class MainActivity : Activity() {
    private val bgDark = Color.parseColor("#0B0E14")
    private val cardBg = Color.parseColor("#131824")
    private val borderCol = Color.parseColor("#232B3D")
    private val accent = Color.parseColor("#4F8CFF")
    private val textPrimary = Color.parseColor("#E6EDF3")
    private val textMuted = Color.parseColor("#8B949E")
    private val okGreen = Color.parseColor("#3FB950")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window.statusBarColor = bgDark
        window.navigationBarColor = bgDark

        val prefs = getSharedPreferences("aether_prefs", MODE_PRIVATE)
        val hw = HardwareDecoderProbe.probe()

        val rootScroll = ScrollView(this).apply {
            setBackgroundColor(bgDark)
            isFillViewport = true
        }
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(44, 48, 44, 48)
        }
        rootScroll.addView(root)

        // Header
        root.addView(TextView(this).apply {
            text = "AETHER"
            textSize = 26f
            typeface = Typeface.DEFAULT_BOLD
            setTextColor(accent)
        })
        root.addView(TextView(this).apply {
            text = buildString {
                append("HW Decoders: ")
                if (hw.hasAv1) append("AV1 ✓  ")
                if (hw.hasHevc) append("HEVC ✓  ")
                if (hw.hasH264) append("H.264 ✓  ")
                if (hw.supports10Bit) append("· 10-bit")
            }
            textSize = 13f
            setTextColor(okGreen)
            setPadding(0, 6, 0, 28)
        })

        // Connection Card
        val connCard = makeCard()
        connCard.addView(makeSectionTitle("Connect to Host PC"))

        val directIpInput = makeInput(
            "Direct LAN IP (leave empty for GCP P2P)",
            prefs.getString("direct_ip", "") ?: ""
        )
        val signalInput = makeInput(
            "GCP Signaling WS URL",
            prefs.getString("signal_url", "ws://35.211.102.215:8443/ws") ?: ""
        )
        val stunInput = makeInput(
            "STUN Server",
            prefs.getString("stun_addr", "35.211.102.215:3478") ?: ""
        )
        val tokenInput = makeInput(
            "Account Token (dev:owner or Google ID)",
            prefs.getString("google_token", "dev:owner") ?: ""
        )
        val targetInput = makeInput(
            "Target Host Device ID",
            prefs.getString("target_id", "aether-win-host") ?: ""
        )
        val inviteInput = makeInput(
            "Friend Invite Code (optional)",
            prefs.getString("invite_code", "") ?: ""
        )

        connCard.addView(makeLabel("Direct LAN IP (optional — overrides GCP P2P)"))
        connCard.addView(directIpInput)
        connCard.addView(makeLabel("GCP Signaling URL"))
        connCard.addView(signalInput)
        connCard.addView(makeLabel("STUN Server"))
        connCard.addView(stunInput)
        connCard.addView(makeLabel("Google Account / Dev Token"))
        connCard.addView(tokenInput)
        connCard.addView(makeLabel("Target Host ID & Invite Code"))
        connCard.addView(targetInput)
        connCard.addView(inviteInput)

        val devicesStatus = TextView(this).apply {
            text = "Tap 'Discover Online Hosts' to query GCP Signaling"
            textSize = 12f
            setTextColor(textMuted)
            setPadding(0, 8, 0, 12)
        }
        val discoverBtn = makeButton("Discover Online Hosts", Color.parseColor("#1C2333")).apply {
            setOnClickListener {
                devicesStatus.text = "Querying GCP Signaling..."
                val url = signalInput.text.toString().trim()
                val tok = tokenInput.text.toString().trim()
                thread {
                    val json = AetherNative.nativeDiscoverDevices(url, tok)
                    runOnUiThread {
                        try {
                            val arr = JSONArray(json)
                            if (arr.length() == 0) {
                                devicesStatus.text = "No online Hosts found for this account."
                            } else {
                                val names = mutableListOf<String>()
                                for (i in 0 until arr.length()) {
                                    val obj = arr.getJSONObject(i)
                                    if (obj.optBoolean("is_host", false)) {
                                        val id = obj.getString("device_id")
                                        names.add("$id (${obj.optString("device_name")})")
                                        targetInput.setText(id)
                                    }
                                }
                                devicesStatus.text = if (names.isEmpty()) {
                                    "Connected (${arr.length()} peer(s), no Host online)."
                                } else {
                                    "Online Hosts: " + names.joinToString(", ")
                                }
                            }
                        } catch (e: Exception) {
                            devicesStatus.text = "Discovery error: ${e.message}"
                        }
                    }
                }
            }
        }
        connCard.addView(discoverBtn)
        connCard.addView(devicesStatus)
        root.addView(connCard)

        // Stream Settings Card
        val cfgCard = makeCard()
        cfgCard.addView(makeSectionTitle("Stream & Controls"))
        val fpsOptions = arrayOf("60 FPS", "90 FPS", "120 FPS")
        val fpsSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, fpsOptions)
            setSelection(prefs.getInt("fps_idx", 2))
            setBackgroundColor(Color.parseColor("#1C2333"))
        }
        val codecOptions = arrayOf("Auto (HEVC -> H.264)", "HEVC (H.265)", "H.264", "AV1 (Experimental)")
        val codecSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, codecOptions)
            setSelection(prefs.getInt("codec_idx", 0).coerceIn(0, codecOptions.size - 1))
            setBackgroundColor(Color.parseColor("#1C2333"))
        }
        val chkGamepad = CheckBox(this).apply {
            text = "Show On-Screen Virtual Gamepad"
            setTextColor(textPrimary)
            isChecked = prefs.getBoolean("show_gamepad", true)
        }
        val chkHud = CheckBox(this).apply {
            text = "Show Latency & FPS Overlay HUD"
            setTextColor(textPrimary)
            isChecked = prefs.getBoolean("show_hud", true)
        }
        val dm = resources.displayMetrics
        val nativeW = maxOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(1280)
        val nativeH = minOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(720)
        val resOptions = arrayOf(
            "Native Phone (${nativeW}x${nativeH})",
            "2560 x 1440 (2K 16:9)",
            "1920 x 1080 (FHD 16:9)",
            "1280 x 720 (HD 16:9)"
        )
        val resSpinner = Spinner(this).apply {
            adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, resOptions)
            setSelection(prefs.getInt("res_idx", 0).coerceIn(0, resOptions.size - 1))
            setBackgroundColor(Color.parseColor("#1C2333"))
        }
        val chkVdd = CheckBox(this).apply {
            text = "Use Virtual Display (VDD)"
            setTextColor(textPrimary)
            isChecked = prefs.getBoolean("use_vdd", true)
            setOnCheckedChangeListener { _, checked ->
                resSpinner.isEnabled = checked
                resSpinner.alpha = if (checked) 1.0f else 0.45f
            }
        }
        resSpinner.isEnabled = chkVdd.isChecked
        resSpinner.alpha = if (chkVdd.isChecked) 1.0f else 0.45f

        cfgCard.addView(makeLabel("Target Refresh Rate"))
        cfgCard.addView(fpsSpinner)
        cfgCard.addView(makeLabel("Video Codec"))
        cfgCard.addView(codecSpinner)
        cfgCard.addView(chkVdd)
        cfgCard.addView(makeLabel("VDD Resolution (when VDD is ON)"))
        cfgCard.addView(resSpinner)
        cfgCard.addView(chkGamepad)
        cfgCard.addView(chkHud)
        root.addView(cfgCard)

        // Connect CTA
        val connectBtn = makeButton("Connect & Stream", accent).apply {
            setOnClickListener {
                val fps = when (fpsSpinner.selectedItemPosition) {
                    0 -> 60
                    1 -> 90
                    else -> 120
                }
                val (vddW, vddH) = when (resSpinner.selectedItemPosition) {
                    1 -> 2560 to 1440
                    2 -> 1920 to 1080
                    3 -> 1280 to 720
                    else -> nativeW to nativeH
                }
                prefs.edit()
                    .putString("direct_ip", directIpInput.text.toString().trim())
                    .putString("signal_url", signalInput.text.toString().trim())
                    .putString("stun_addr", stunInput.text.toString().trim())
                    .putString("google_token", tokenInput.text.toString().trim())
                    .putString("target_id", targetInput.text.toString().trim())
                    .putString("invite_code", inviteInput.text.toString().trim())
                    .putInt("fps_idx", fpsSpinner.selectedItemPosition)
                    .putInt("codec_idx", codecSpinner.selectedItemPosition)
                    .putInt("res_idx", resSpinner.selectedItemPosition)
                    .putBoolean("use_vdd", chkVdd.isChecked)
                    .putBoolean("show_gamepad", chkGamepad.isChecked)
                    .putBoolean("show_hud", chkHud.isChecked)
                    .apply()

                val intent = Intent(this@MainActivity, AetherStreamActivity::class.java).apply {
                    putExtra("direct_ip", directIpInput.text.toString().trim())
                    putExtra("signal_url", signalInput.text.toString().trim())
                    putExtra("stun_addr", stunInput.text.toString().trim())
                    putExtra("google_token", tokenInput.text.toString().trim())
                    putExtra("target_id", targetInput.text.toString().trim())
                    putExtra("invite_code", inviteInput.text.toString().trim())
                    putExtra("max_fps", fps)
                    putExtra("codec_pref", codecSpinner.selectedItemPosition)
                    putExtra("use_vdd", chkVdd.isChecked)
                    putExtra("vdd_width", vddW)
                    putExtra("vdd_height", vddH)
                    putExtra("show_gamepad", chkGamepad.isChecked)
                    putExtra("show_hud", chkHud.isChecked)
                }
                startActivity(intent)
            }
        }
        root.addView(connectBtn)

        setContentView(rootScroll)
    }

    private fun makeCard(): LinearLayout = LinearLayout(this).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(32, 28, 32, 28)
        background = GradientDrawable().apply {
            setColor(cardBg)
            cornerRadius = 24f
            setStroke(2, borderCol)
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        )
        lp.bottomMargin = 28
        layoutParams = lp
    }

    private fun makeSectionTitle(title: String) = TextView(this).apply {
        text = title
        textSize = 17f
        typeface = Typeface.DEFAULT_BOLD
        setTextColor(textPrimary)
        setPadding(0, 0, 0, 16)
    }

    private fun makeLabel(label: String) = TextView(this).apply {
        text = label
        textSize = 12f
        setTextColor(textMuted)
        setPadding(0, 8, 0, 4)
    }

    private fun makeInput(hintText: String, initial: String) = EditText(this).apply {
        hint = hintText
        setText(initial)
        setTextColor(textPrimary)
        setHintTextColor(textMuted)
        textSize = 14f
        setPadding(24, 18, 24, 18)
        background = GradientDrawable().apply {
            setColor(bgDark)
            cornerRadius = 14f
            setStroke(2, borderCol)
        }
        val lp = LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.MATCH_PARENT,
            LinearLayout.LayoutParams.WRAP_CONTENT
        )
        lp.bottomMargin = 10
        layoutParams = lp
    }

    private fun makeButton(label: String, color: Int) = Button(this).apply {
        text = label
        textSize = 15f
        typeface = Typeface.DEFAULT_BOLD
        setTextColor(Color.WHITE)
        gravity = Gravity.CENTER
        setPadding(24, 24, 24, 24)
        background = GradientDrawable().apply {
            setColor(color)
            cornerRadius = 18f
        }
    }
}
