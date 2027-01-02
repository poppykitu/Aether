import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  DisplayInfo,
  InvitePermissionsPayload,
  NetworkProbeResult,
  UiStateSnapshot,
  UpdateInfo,
  UpdateSettingsPayload,
} from "../types/aether";

export const STATE_EVENT = "aether://state-updated";

export const aetherApi = {
  getState: () => invoke<UiStateSnapshot>("get_state"),
  restoreSession: () => invoke<boolean>("restore_session"),
  startLoginQr: () => invoke<UiStateSnapshot>("start_login_qr"),
  cancelLoginQr: () => invoke<void>("cancel_login_qr"),
  startGoogleLogin: () => invoke<string>("start_google_login"),
  cancelGoogleLogin: () => invoke<void>("cancel_google_login"),
  devLogin: (devSub?: string) => invoke<void>("dev_login", { devSub }),
  signOut: () => invoke<void>("sign_out"),
  refreshDevices: () => invoke<void>("refresh_devices"),
  createPairQr: () => invoke<void>("create_pair_qr"),
  clearPairQr: () => invoke<void>("clear_pair_qr"),
  createInvite: (payload: InvitePermissionsPayload) =>
    invoke<void>("create_invite", { payload }),
  updateSettings: (payload: UpdateSettingsPayload) =>
    invoke<UiStateSnapshot>("update_settings", { payload }),
  respondApproval: (requestId: number, allow: boolean, remember: boolean) =>
    invoke<void>("respond_approval", { requestId, allow, remember }),
  disconnectActiveSession: (sessionId: number) =>
    invoke<void>("disconnect_active_session", { sessionId }),
  connectDevice: (targetDeviceId: string, targetDeviceName: string, inviteCode?: string) =>
    invoke<void>("connect_device", { targetDeviceId, targetDeviceName, inviteCode }),
  disconnectClient: () => invoke<void>("disconnect_client"),
  listInvites: () => invoke<void>("list_invites"),
  revokeInvite: (inviteCode: string) => invoke<void>("revoke_invite", { inviteCode }),
  removeTrustedDevice: (deviceId: string) =>
    invoke<void>("remove_trusted_device", { deviceId }),
  listDisplays: () => invoke<DisplayInfo[]>("list_displays"),
  toggleHost: (enable: boolean) => invoke<UiStateSnapshot>("toggle_host", { enable }),
  regenerateLanPin: () => invoke<string>("regenerate_lan_pin"),
  probeNetworkQuality: () => invoke<NetworkProbeResult>("probe_network_quality"),
  clearLogs: () => invoke<void>("clear_logs"),
  getLogFilePath: () => invoke<string | null>("get_log_file_path"),
  openLogFile: () => invoke<void>("open_log_file"),
  getAppVersion: () => invoke<string>("get_app_version"),
  checkForUpdate: () => invoke<UpdateInfo>("check_for_update"),
  downloadAndInstallUpdate: (info: UpdateInfo) =>
    invoke<string>("download_and_install_update", {
      assetUrl: info.asset_url,
      assetName: info.asset_name,
      assetSize: info.asset_size,
      assetSha256: info.asset_sha256,
    }),
  onStateUpdated: (cb: (snap: UiStateSnapshot) => void): Promise<UnlistenFn> =>
    listen<UiStateSnapshot>(STATE_EVENT, (event) => cb(event.payload)),
};
