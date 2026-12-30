package app.aether.stream

import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Laptop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color as ComposeColor
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import app.aether.stream.data.AetherPrefs
import app.aether.stream.data.GoogleAuthClient
import app.aether.stream.data.VddResolution
import app.aether.stream.ui.components.InviteCodeDialog
import app.aether.stream.ui.screens.AuthScreen
import app.aether.stream.ui.screens.MainShellScreen
import app.aether.stream.ui.screens.QrScanScreen
import app.aether.stream.ui.state.AetherViewModel
import app.aether.stream.ui.state.AppRoute
import app.aether.stream.ui.theme.AetherColors
import app.aether.stream.ui.theme.AetherTheme

class MainActivity : ComponentActivity() {
    private val vm: AetherViewModel by viewModels()

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT)
        )

        handleIncomingIntent(intent)

        setContent {
            AetherTheme {
                val state by vm.uiState.collectAsStateWithLifecycle()
                var showInviteDialog by remember { mutableStateOf(false) }

                BackHandler(enabled = state.route == AppRoute.QR_SCAN) {
                    vm.closeQrScanner()
                }

                AnimatedContent(
                    targetState = state.route,
                    transitionSpec = { fadeIn() togetherWith fadeOut() },
                    label = "aether_route"
                ) { route ->
                    when (route) {
                        AppRoute.AUTH -> {
                            AuthScreen(
                                isLoading = state.isClaimingQr,
                                rememberSession = state.rememberSession,
                                errorMessage = state.errorMessage,
                                onToggleRememberSession = vm::setRememberSession,
                                onGoogleSignIn = { vm.loginWithGoogle(this@MainActivity) },
                                onScanQr = vm::openQrScanner,
                                onQuickLogin = { vm.loginWithDevAccount() }
                            )
                        }

                        AppRoute.QR_SCAN -> {
                            QrScanScreen(
                                isClaiming = state.isClaimingQr,
                                errorMessage = state.errorMessage,
                                onQrDetected = vm::handleQrPayload,
                                onClose = vm::closeQrScanner
                            )
                        }

                        AppRoute.DEVICES -> {
                            MainShellScreen(
                                state = state,
                                onSelectTab = vm::selectTab,
                                onRefresh = vm::refreshDevices,
                                onConnectDevice = { host ->
                                    launchStream(
                                        targetId = host.deviceId,
                                        hostName = host.deviceName.ifBlank { host.deviceId },
                                        inviteCode = "",
                                        authToken = state.authToken
                                    )
                                },
                                onConnectDirectIp = { ip ->
                                    launchStream(
                                        targetId = "lan-$ip",
                                        hostName = "Host LAN ($ip)",
                                        inviteCode = "",
                                        authToken = state.authToken,
                                        overrideDirectIp = ip
                                    )
                                },
                                onOpenQrScanner = vm::openQrScanner,
                                onOpenInviteDialog = { showInviteDialog = true },
                                onUpdateConfig = vm::updateStreamConfig,
                                onRunNetworkProbe = vm::runNetworkProbe,
                                onApplyRecommendation = vm::applyNetworkRecommendation,
                                onToggleRememberSession = vm::setRememberSession,
                                onSignOut = vm::signOut
                            )
                        }
                    }
                }

                if (showInviteDialog) {
                    InviteCodeDialog(
                        onDismiss = { showInviteDialog = false },
                        onConnectWithInvite = { hostId, inviteCode ->
                            showInviteDialog = false
                            launchStream(
                                targetId = hostId,
                                hostName = hostId,
                                inviteCode = inviteCode,
                                authToken = state.authToken
                            )
                        }
                    )
                }

                // Zalo-style PC Login Confirmation BottomSheet
                state.pendingLoginApproval?.let { pending ->
                    ModalBottomSheet(
                        onDismissRequest = {
                            if (!state.isApprovingLogin) vm.dismissLoginApproval()
                        },
                        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
                        containerColor = ComposeColor(0xFF141720)
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .navigationBarsPadding()
                                .padding(horizontal = 20.dp, vertical = 12.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(16.dp)
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(48.dp)
                                    .clip(RoundedCornerShape(16.dp))
                                    .background(ComposeColor(0x266B8AFF)),
                                contentAlignment = Alignment.Center
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Laptop,
                                    contentDescription = null,
                                    tint = AetherColors.Primary,
                                    modifier = Modifier.size(24.dp)
                                )
                            }

                            Column(
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(6.dp)
                            ) {
                                Text(
                                    text = "Đăng nhập trên máy tính?",
                                    color = AetherColors.TextPrimary,
                                    fontSize = 18.sp,
                                    fontWeight = FontWeight.Bold
                                )
                                Text(
                                    text = "Xác nhận cho phép thiết bị dưới đây đăng nhập vào tài khoản Aether của bạn.",
                                    color = AetherColors.TextSecondary,
                                    fontSize = 12.5.sp,
                                    textAlign = TextAlign.Center
                                )
                            }

                            Surface(
                                shape = RoundedCornerShape(18.dp),
                                color = AetherColors.SurfaceInset,
                                modifier = Modifier.fillMaxWidth()
                            ) {
                                Column(
                                    modifier = Modifier.padding(16.dp),
                                    verticalArrangement = Arrangement.spacedBy(8.dp)
                                ) {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween
                                    ) {
                                        Text("Máy tính", color = AetherColors.TextMuted, fontSize = 12.sp)
                                        Text(
                                            text = pending.deviceName.ifBlank { pending.deviceId },
                                            color = AetherColors.TextPrimary,
                                            fontSize = 12.5.sp,
                                            fontWeight = FontWeight.SemiBold
                                        )
                                    }
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        horizontalArrangement = Arrangement.SpaceBetween
                                    ) {
                                        Text("Mã thiết bị", color = AetherColors.TextMuted, fontSize = 12.sp)
                                        Text(
                                            text = pending.deviceId,
                                            color = AetherColors.TextSecondary,
                                            fontSize = 12.sp,
                                            fontFamily = FontFamily.Monospace
                                        )
                                    }
                                }
                            }

                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(10.dp)
                            ) {
                                Surface(
                                    onClick = vm::dismissLoginApproval,
                                    enabled = !state.isApprovingLogin,
                                    modifier = Modifier
                                        .weight(1f)
                                        .defaultMinSize(minHeight = 50.dp),
                                    shape = RoundedCornerShape(18.dp),
                                    color = AetherColors.SurfaceContainerHighest
                                ) {
                                    Box(contentAlignment = Alignment.Center) {
                                        Text(
                                            text = "Từ chối",
                                            color = AetherColors.TextPrimary,
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.SemiBold
                                        )
                                    }
                                }

                                Button(
                                    onClick = vm::confirmLoginApproval,
                                    enabled = !state.isApprovingLogin,
                                    modifier = Modifier
                                        .weight(1f)
                                        .defaultMinSize(minHeight = 50.dp),
                                    shape = CircleShape,
                                    colors = ButtonDefaults.buttonColors(
                                        containerColor = AetherColors.Primary,
                                        contentColor = AetherColors.OnPrimary
                                    )
                                ) {
                                    Text(
                                        text = if (state.isApprovingLogin) "Đang duyệt…" else "Cho phép",
                                        fontSize = 13.sp,
                                        fontWeight = FontWeight.Bold
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIncomingIntent(intent)
    }

    private fun handleIncomingIntent(intent: Intent?) {
        val uri: Uri = intent?.data ?: return
        if (GoogleAuthClient.isOAuthRedirect(uri)) {
            vm.handleGoogleOAuthRedirect(uri)
            return
        }
        val raw = uri.toString()
        if (raw.startsWith("aether://pair", ignoreCase = true) ||
            raw.startsWith("aether://login", ignoreCase = true)
        ) {
            vm.handleQrPayload(raw)
        }
    }

    private fun launchStream(
        targetId: String,
        hostName: String,
        inviteCode: String,
        authToken: String,
        overrideDirectIp: String? = null
    ) {
        val prefs = AetherPrefs(this)
        val cfg = prefs.loadStreamConfig()
        val dm = resources.displayMetrics
        val nativeW = maxOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(1280)
        val nativeH = minOf(dm.widthPixels, dm.heightPixels).coerceAtLeast(720)
        val (vddW, vddH) = when (cfg.vddResolution) {
            VddResolution.QHD -> 2560 to 1440
            VddResolution.FHD -> 1920 to 1080
            VddResolution.HD -> 1280 to 720
            VddResolution.NATIVE -> nativeW to nativeH
        }

        val intent = Intent(this, AetherStreamActivity::class.java).apply {
            putExtra("direct_ip", overrideDirectIp ?: cfg.directIp)
            putExtra("signal_url", cfg.signalUrl)
            putExtra("stun_addr", cfg.stunAddr)
            putExtra("google_token", authToken)
            putExtra("target_id", targetId)
            putExtra("host_name", hostName)
            putExtra("invite_code", inviteCode)
            putExtra("max_fps", cfg.fps)
            putExtra("codec_pref", cfg.codecPref.index)
            putExtra("quality_preset", cfg.qualityPreset.key)
            putExtra("max_bitrate_kbps", cfg.effectiveMaxBitrateKbps())
            putExtra("stream_scale", cfg.streamScale.key)
            putExtra("use_vdd", cfg.useVdd)
            putExtra("vdd_width", vddW)
            putExtra("vdd_height", vddH)
            putExtra("show_gamepad", cfg.showGamepad)
            putExtra("show_hud", cfg.showHud)
        }
        startActivity(intent)
    }
}
