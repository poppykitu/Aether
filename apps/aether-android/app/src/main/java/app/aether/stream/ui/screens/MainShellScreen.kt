package app.aether.stream.ui.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.aether.stream.data.HostDevice
import app.aether.stream.data.StreamConfig
import app.aether.stream.ui.components.M3FloatingNavigationBar
import app.aether.stream.ui.state.AetherUiState
import app.aether.stream.ui.state.AndroidMainTab
import app.aether.stream.ui.theme.AetherColors

@Composable
fun MainShellScreen(
    state: AetherUiState,
    onSelectTab: (AndroidMainTab) -> Unit,
    onRefresh: () -> Unit,
    onConnectDevice: (HostDevice) -> Unit,
    onConnectDirectIp: (String) -> Unit,
    onOpenQrScanner: () -> Unit,
    onOpenInviteDialog: () -> Unit,
    onUpdateConfig: (StreamConfig) -> Unit,
    onRunNetworkProbe: () -> Unit,
    onApplyRecommendation: () -> Unit,
    onToggleRememberSession: (Boolean) -> Unit,
    onSignOut: () -> Unit
) {
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(AetherColors.Background)
    ) {
        AnimatedContent(
            targetState = state.activeTab,
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            label = "android_main_tab",
            modifier = Modifier.fillMaxSize()
        ) { tab ->
            when (tab) {
                AndroidMainTab.HOME -> HomeTab(
                    devices = state.devices,
                    streamConfig = state.streamConfig,
                    isLoading = state.isLoadingDevices,
                    errorMessage = state.errorMessage,
                    onRefresh = onRefresh,
                    onConnectDevice = onConnectDevice,
                    onConnectDirectIp = onConnectDirectIp,
                    onOpenQrScanner = onOpenQrScanner,
                    onOpenInviteDialog = onOpenInviteDialog
                )

                AndroidMainTab.SETTINGS -> SettingsTab(
                    config = state.streamConfig,
                    hardwareCaps = state.hardwareCaps,
                    isProbingNetwork = state.isProbingNetwork,
                    networkProbe = state.networkProbe,
                    onUpdate = onUpdateConfig,
                    onRunNetworkProbe = onRunNetworkProbe,
                    onApplyRecommendation = onApplyRecommendation
                )

                AndroidMainTab.ACCOUNT -> AccountTab(
                    userLabel = state.userLabel,
                    rememberSession = state.rememberSession,
                    hardwareCaps = state.hardwareCaps,
                    onToggleRememberSession = onToggleRememberSession,
                    onOpenQrScanner = onOpenQrScanner,
                    onSignOut = onSignOut
                )
            }
        }

        // Soft bottom fade scrim behind the floating dock
        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(92.dp)
                .background(
                    Brush.verticalGradient(
                        colors = listOf(
                            Color.Transparent,
                            AetherColors.Background.copy(alpha = 0.8f),
                            AetherColors.Background
                        )
                    )
                )
        )

        // Material 3 Expressive Detached Floating Capsule Dock
        M3FloatingNavigationBar(
            activeTab = state.activeTab,
            onSelectTab = onSelectTab,
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .navigationBarsPadding()
                .padding(bottom = 12.dp)
        )
    }
}
