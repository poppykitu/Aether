package app.aether.stream.ui.state

import app.aether.stream.HardwareCaps
import app.aether.stream.data.HostDevice
import app.aether.stream.data.LoginQrPayload
import app.aether.stream.data.NetworkProbeResult
import app.aether.stream.data.StreamConfig

enum class AppRoute {
    AUTH,
    QR_SCAN,
    DEVICES
}

enum class AndroidMainTab {
    HOME,
    SETTINGS,
    ACCOUNT
}

data class AetherUiState(
    val route: AppRoute = AppRoute.AUTH,
    val activeTab: AndroidMainTab = AndroidMainTab.HOME,
    val isSignedIn: Boolean = false,
    val rememberSession: Boolean = true,
    val userLabel: String = "",
    val authToken: String = "",
    val devices: List<HostDevice> = emptyList(),
    val isLoadingDevices: Boolean = false,
    val isClaimingQr: Boolean = false,
    val pendingLoginApproval: LoginQrPayload? = null,
    val isApprovingLogin: Boolean = false,
    val isProbingNetwork: Boolean = false,
    val networkProbe: NetworkProbeResult? = null,
    val errorMessage: String? = null,
    val streamConfig: StreamConfig = StreamConfig(),
    val hardwareCaps: HardwareCaps = HardwareCaps(
        hasAv1 = false,
        hasHevc = true,
        hasH264 = true,
        supports10Bit = false
    )
)
