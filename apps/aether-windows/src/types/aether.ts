export type NavSection = "client" | "host" | "invites" | "settings";
export type DeviceMode = "both" | "host" | "client";
export type CodecOption = "auto" | "hevc" | "h264" | "av1";
export type FpsOption = 60 | 90 | 120;
export type VddResolution = "native" | "1440p" | "1080p" | "720p";
export type HostRenderScale = "auto" | "100" | "75" | "50";
export type QualityPreset = "auto" | "low" | "balanced" | "high" | "ultra" | "custom";

export interface DeviceRecord {
  device_id: string;
  device_name: string;
  owner_sub: string;
  is_host: boolean;
  noise_public_key_b64: string;
}

export interface ActiveLoginQr {
  login_token: string;
  qr_payload: string;
  expires_at_unix: number;
}

export interface ActivePairQr {
  pair_token: string;
  qr_payload: string;
  expires_at_unix: number;
}

export interface StreamSettings {
  fps: FpsOption;
  codec: CodecOption;
  resolution: VddResolution;
  quality_preset?: QualityPreset;
  render_scale?: HostRenderScale;
  use_vdd: boolean;
  show_hud: boolean;
  max_bitrate_kbps?: number | null;
  min_bitrate_kbps?: number | null;
  audio_enabled?: boolean;
  mute_host_audio?: boolean;
  output_index?: number;
  privacy_blank_monitors?: boolean;
  auto_tablet_mode?: boolean;
}

export interface NetworkProbeResult {
  rtt_ms: number;
  jitter_ms: number;
  loss_pct: number;
  is_lan: boolean;
  grade: string;
  recommended_preset: QualityPreset;
  recommended_bitrate_mbps: number;
  recommended_scale: HostRenderScale;
  summary: string;
}

export interface InviteInfo {
  invite_code: string;
  host_device_id: string;
  permissions: number;
}

export interface SessionStats {
  session_id: number;
  fps: number;
  bitrate_kbps: number;
  rtt_ms: number;
  loss_ppm: number;
}

export interface DisplayInfo {
  index: number;
  name: string;
  width: number;
  height: number;
  is_primary: boolean;
}

export interface PendingApproval {
  request_id: number;
  from_device: string;
  from_user: string;
  perms_label: string;
}

export interface ClientSession {
  target_device_id: string;
  target_device_name: string;
  status: string;
}

export interface ActiveSession {
  session_id: number;
  peer: string;
  route: string;
  codec: string;
}

export interface UiStateSnapshot {
  signed_in: boolean;
  auth_mode: string;
  user_sub: string | null;
  user_email: string | null;
  signal_url: string;
  stun_url: string;
  device_id: string;
  device_name: string;
  oauth_pending: boolean;
  devices: DeviceRecord[];
  login_qr: ActiveLoginQr | null;
  login_qr_loading: boolean;
  login_qr_error: string | null;
  pair_qr: ActivePairQr | null;
  last_invite_code: string | null;
  invites: InviteInfo[];
  last_error: string | null;
  stream_settings: StreamSettings;
  host_running: boolean;
  host_lan_pin: string | null;
  direct_lan_enabled: boolean;
  reject_when_busy: boolean;
  minimize_to_tray: boolean;
  auto_start: boolean;
  auto_start_admin: boolean;
  onboarding_system_prompted: boolean;
  is_admin: boolean;
  service_installed: boolean;
  service_running: boolean;
  trusted_devices: string[];
  pending_approval: PendingApproval | null;
  active_session: ActiveSession | null;
  session_stats: SessionStats | null;
  device_mode: DeviceMode;
  client_session: ClientSession | null;
  logs: string[];
}

export interface InvitePermissionsPayload {
  mouse_kb: boolean;
  gamepad: boolean;
  mic: boolean;
  clipboard: boolean;
}

export interface UpdateSettingsPayload {
  signal_url?: string;
  stun_url?: string;
  device_id?: string;
  device_name?: string;
  stream_settings?: StreamSettings;
  direct_lan_enabled?: boolean;
  reject_when_busy?: boolean;
  minimize_to_tray?: boolean;
  auto_start?: boolean;
  auto_start_admin?: boolean;
  device_mode?: DeviceMode;
}

export interface UpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  release_notes: string;
  asset_name: string | null;
  asset_url: string | null;
  asset_size: number;
  asset_sha256: string | null;
  published_at: string | null;
}

export const QUALITY_PRESET_BITRATE_KBPS: Record<Exclude<QualityPreset, "auto" | "custom">, number> = {
  low: 8_000,
  balanced: 20_000,
  high: 40_000,
  ultra: 75_000,
};

export function inferQualityPreset(ss: StreamSettings): QualityPreset {
  if (ss.quality_preset) return ss.quality_preset;
  const maxKbps = ss.max_bitrate_kbps;
  if (!maxKbps) return "auto";
  if (maxKbps <= 10_000) return "low";
  if (maxKbps <= 24_000) return "balanced";
  if (maxKbps <= 48_000) return "high";
  if (maxKbps <= 80_000) return "ultra";
  return "custom";
}

export function describePermissionBitmask(mask: number): string {
  const list: string[] = [];
  if ((mask & 0x08) !== 0) list.push("Tay cầm Xbox 360 ảo");
  if ((mask & 0x10) !== 0) list.push("Micro");
  if ((mask & 0x06) !== 0) list.push("Chuột & Bàn phím");
  if ((mask & 0x20) !== 0) list.push("Bảng nhớ tạm");
  return list.length > 0 ? list.join(" · ") : "Chỉ xem màn hình";
}
