package app.aether.stream.ui.state

import android.app.Application
import android.content.Context
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import app.aether.stream.HardwareDecoderProbe
import app.aether.stream.data.AetherDefaults
import app.aether.stream.data.AetherPrefs
import app.aether.stream.data.AetherRepository
import app.aether.stream.data.GoogleAuthClient
import app.aether.stream.data.NetworkQualityProbe
import app.aether.stream.data.PendingAndroidOAuth
import app.aether.stream.data.QrPairParser
import app.aether.stream.data.QrPayload
import app.aether.stream.data.StreamConfig
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

class AetherViewModel(application: Application) : AndroidViewModel(application) {
    private val prefs = AetherPrefs(application)
    private val repo = AetherRepository()
    private var pendingOAuth: PendingAndroidOAuth? = null

    private val _uiState = MutableStateFlow(loadInitialState())
    val uiState: StateFlow<AetherUiState> = _uiState.asStateFlow()

    init {
        if (_uiState.value.isSignedIn) {
            refreshDevices()
        }
    }

    private fun loadInitialState(): AetherUiState {
        val remember = prefs.isRememberSession()
        val token = if (remember) prefs.getAuthToken() else ""
        val label = prefs.getUserLabel().ifBlank {
            if (token.startsWith("dev:")) token else "Đã ghép nối"
        }
        val config = prefs.loadStreamConfig()
        val hw = HardwareDecoderProbe.probe()
        val signedIn = token.isNotBlank()
        return AetherUiState(
            route = if (signedIn) AppRoute.DEVICES else AppRoute.AUTH,
            activeTab = AndroidMainTab.HOME,
            isSignedIn = signedIn,
            rememberSession = remember,
            userLabel = if (signedIn) label else "",
            authToken = token,
            streamConfig = config,
            hardwareCaps = hw
        )
    }

    fun selectTab(tab: AndroidMainTab) {
        _uiState.update { it.copy(activeTab = tab, errorMessage = null) }
    }

    fun setRememberSession(remember: Boolean) {
        prefs.setRememberSession(remember)
        _uiState.update { it.copy(rememberSession = remember) }
    }

    fun openQrScanner() {
        _uiState.update { it.copy(route = AppRoute.QR_SCAN, errorMessage = null) }
    }

    fun closeQrScanner() {
        _uiState.update {
            it.copy(
                route = if (it.isSignedIn) AppRoute.DEVICES else AppRoute.AUTH,
                errorMessage = null
            )
        }
    }

    fun loginWithGoogle(activityContext: Context) {
        if (_uiState.value.isClaimingQr) return
        _uiState.update { it.copy(errorMessage = null) }
        runCatching {
            pendingOAuth = GoogleAuthClient.launchBrowserSignIn(activityContext)
        }.onFailure { err ->
            _uiState.update {
                it.copy(errorMessage = err.message ?: "Không thể mở trình duyệt đăng nhập Google")
            }
        }
    }

    fun handleGoogleOAuthRedirect(uri: Uri) {
        val pending = pendingOAuth ?: return
        pendingOAuth = null
        val signalUrl = _uiState.value.streamConfig.signalUrl
        _uiState.update { it.copy(isClaimingQr = true, errorMessage = null) }

        viewModelScope.launch {
            val result = GoogleAuthClient.completeRedirectSignIn(uri, pending, signalUrl)
            result.onSuccess { session ->
                val label = session.email.ifBlank { session.userSub.ifBlank { "Google" } }
                if (_uiState.value.rememberSession) {
                    prefs.saveSession(session.deviceToken, label)
                }
                _uiState.update {
                    it.copy(
                        route = AppRoute.DEVICES,
                        activeTab = AndroidMainTab.HOME,
                        isSignedIn = true,
                        authToken = session.deviceToken,
                        userLabel = label,
                        isClaimingQr = false,
                        errorMessage = null
                    )
                }
                refreshDevices()
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isClaimingQr = false,
                        errorMessage = err.message ?: "Đăng nhập Google thất bại"
                    )
                }
            }
        }
    }

    fun loginWithDevAccount(accountId: String = AetherDefaults.DEV_TOKEN) {
        val token = accountId.trim().ifBlank { AetherDefaults.DEV_TOKEN }
        if (_uiState.value.rememberSession) {
            prefs.saveSession(token, token)
        }
        _uiState.update {
            it.copy(
                route = AppRoute.DEVICES,
                activeTab = AndroidMainTab.HOME,
                isSignedIn = true,
                authToken = token,
                userLabel = token,
                errorMessage = null
            )
        }
        refreshDevices()
    }

    fun handleQrPayload(rawQr: String) {
        if (_uiState.value.isClaimingQr || _uiState.value.isApprovingLogin) return
        val parsed = QrPairParser.parseAny(rawQr)
        parsed.onFailure { err ->
            _uiState.update { it.copy(errorMessage = err.message ?: "Mã QR không hợp lệ") }
            return
        }
        when (val qr = parsed.getOrThrow()) {
            is QrPayload.Login -> {
                if (!_uiState.value.isSignedIn) {
                    _uiState.update {
                        it.copy(
                            route = AppRoute.AUTH,
                            errorMessage = "Vui lòng đăng nhập trên điện thoại trước khi duyệt đăng nhập máy tính."
                        )
                    }
                    return
                }
                _uiState.update {
                    it.copy(
                        route = AppRoute.DEVICES,
                        pendingLoginApproval = qr.payload,
                        errorMessage = null
                    )
                }
            }

            is QrPayload.Pair -> {
                val payload = qr.payload
                _uiState.update { it.copy(isClaimingQr = true, errorMessage = null) }

                viewModelScope.launch {
                    val result = repo.claimPairQr(payload)
                    result.onSuccess { claimed ->
                        val updatedConfig = _uiState.value.streamConfig.copy(
                            signalUrl = payload.signalUrl,
                            stunAddr = payload.stunAddr
                        )
                        prefs.saveStreamConfig(updatedConfig)
                        val label = claimed.userSub.ifBlank { payload.hostName.ifBlank { "Đã ghép nối" } }
                        if (_uiState.value.rememberSession) {
                            prefs.saveSession(claimed.deviceToken, label)
                        }

                        _uiState.update {
                            it.copy(
                                route = AppRoute.DEVICES,
                                activeTab = AndroidMainTab.HOME,
                                isSignedIn = true,
                                authToken = claimed.deviceToken,
                                userLabel = label,
                                devices = claimed.devices,
                                streamConfig = updatedConfig,
                                isClaimingQr = false,
                                errorMessage = null
                            )
                        }
                    }.onFailure { err ->
                        _uiState.update {
                            it.copy(
                                isClaimingQr = false,
                                errorMessage = err.message ?: "Ghép nối thất bại"
                            )
                        }
                    }
                }
            }
        }
    }

    fun confirmLoginApproval() {
        val current = _uiState.value
        val pending = current.pendingLoginApproval ?: return
        if (!current.isSignedIn || current.isApprovingLogin) return

        _uiState.update { it.copy(isApprovingLogin = true, errorMessage = null) }
        viewModelScope.launch {
            val result = repo.approveLoginQr(current.authToken, pending)
            result.onSuccess {
                _uiState.update {
                    it.copy(
                        pendingLoginApproval = null,
                        isApprovingLogin = false,
                        errorMessage = null
                    )
                }
                refreshDevices()
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        pendingLoginApproval = null,
                        isApprovingLogin = false,
                        errorMessage = err.message ?: "Duyệt đăng nhập máy tính thất bại"
                    )
                }
            }
        }
    }

    fun dismissLoginApproval() {
        _uiState.update { it.copy(pendingLoginApproval = null, isApprovingLogin = false) }
    }

    fun refreshDevices() {
        val current = _uiState.value
        if (!current.isSignedIn || current.isLoadingDevices) return
        _uiState.update { it.copy(isLoadingDevices = true, errorMessage = null) }

        viewModelScope.launch {
            val result = repo.discoverHosts(current.streamConfig.signalUrl, current.authToken)
            result.onSuccess { hosts ->
                _uiState.update {
                    it.copy(
                        devices = hosts,
                        isLoadingDevices = false,
                        errorMessage = null
                    )
                }
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isLoadingDevices = false,
                        errorMessage = err.message ?: "Không thể tải danh sách thiết bị"
                    )
                }
            }
        }
    }

    fun runNetworkProbe() {
        if (_uiState.value.isProbingNetwork) return
        val cfg = _uiState.value.streamConfig
        _uiState.update { it.copy(isProbingNetwork = true) }
        viewModelScope.launch {
            val res = NetworkQualityProbe.probe(getApplication(), cfg)
            _uiState.update { it.copy(isProbingNetwork = false, networkProbe = res) }
        }
    }

    fun applyNetworkRecommendation() {
        val probe = _uiState.value.networkProbe ?: return
        val next = _uiState.value.streamConfig.copy(
            qualityPreset = probe.recommendedPreset,
            customBitrateMbps = probe.recommendedBitrateMbps,
            streamScale = probe.recommendedScale
        )
        updateStreamConfig(next)
    }

    fun updateStreamConfig(newConfig: StreamConfig) {
        prefs.saveStreamConfig(newConfig)
        _uiState.update { it.copy(streamConfig = newConfig) }
    }

    fun clearError() {
        _uiState.update { it.copy(errorMessage = null) }
    }

    fun signOut() {
        prefs.clearSession()
        _uiState.update {
            it.copy(
                route = AppRoute.AUTH,
                activeTab = AndroidMainTab.HOME,
                isSignedIn = false,
                authToken = "",
                userLabel = "",
                devices = emptyList(),
                errorMessage = null
            )
        }
    }
}
