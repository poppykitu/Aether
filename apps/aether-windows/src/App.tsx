import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  KeyRound,
  LogOut,
  Minus,
  Monitor,
  PhoneOff,
  QrCode,
  RefreshCw,
  Search,
  Server,
  Shield,
  SlidersHorizontal,
  Smartphone,
  Square,
  UserPlus,
  Users,
  X,
} from "lucide-react";
import { aetherApi } from "./api/tauri";
import type {
  DeviceRecord,
  DisplayInfo,
  InvitePermissionsPayload,
  NavSection,
  NetworkProbeResult,
  UiStateSnapshot,
  UpdateSettingsPayload,
} from "./types/aether";
import { BrandMark, SegmentedControl } from "./components/UiPrimitives";
import { AuthScreen } from "./screens/AuthScreen";
import { HostStatusBanner } from "./components/HostStatusBanner";
import { DeviceCard } from "./components/DeviceCard";
import { PairQrModal } from "./components/PairQrModal";
import { LanPinModal } from "./components/LanPinModal";
import { InviteModal } from "./components/InviteModal";
import { ApprovalModal } from "./components/ApprovalModal";
import { ConnectInviteModal } from "./components/ConnectInviteModal";
import { SettingsView } from "./components/SettingsView";
import { CoopInvitesView } from "./components/CoopInvitesView";
import { EASE_SMOOTH, SPRING_SNAPPY, viewTransitionVariants } from "./lib/motion";

type DeviceFilter = "all" | "hosts";

const INITIAL_STATE: UiStateSnapshot = {
  signed_in: false,
  auth_mode: "none",
  user_sub: null,
  user_email: null,
  signal_url: "https://bwfoyyxgiqpsdjkfniml.supabase.co",
  stun_url: "stun.l.google.com:19302",
  device_id: "aether-win-host",
  device_name: "Aether-Windows-Host",
  oauth_pending: false,
  devices: [],
  login_qr: null,
  login_qr_loading: true,
  login_qr_error: null,
  pair_qr: null,
  last_invite_code: null,
  invites: [],
  last_error: null,
  stream_settings: {
    fps: 120,
    codec: "auto",
    resolution: "native",
    quality_preset: "auto",
    render_scale: "auto",
    use_vdd: true,
    show_hud: true,
    max_bitrate_kbps: null,
    audio_enabled: true,
    privacy_blank_monitors: false,
    auto_tablet_mode: false,
  },
  host_running: false,
  host_lan_pin: null,
  direct_lan_enabled: true,
  reject_when_busy: true,
  minimize_to_tray: true,
  auto_start: false,
  auto_start_admin: false,
  onboarding_system_prompted: true,
  is_admin: false,
  service_installed: false,
  service_running: false,
  trusted_devices: [],
  pending_approval: null,
  active_session: null,
  session_stats: null,
  device_mode: "both",
  client_session: null,
  logs: [],
};

export const App: React.FC = () => {
  const [state, setState] = useState<UiStateSnapshot>(INITIAL_STATE);
  const [bootChecking, setBootChecking] = useState(true);
  const [activeNav, setActiveNav] = useState<NavSection>("client");
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [busyAction, setBusyAction] = useState<"google" | "dev" | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);

  const [deviceFilter, setDeviceFilter] = useState<DeviceFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [pairModalOpen, setPairModalOpen] = useState(false);
  const [pinModalOpen, setPinModalOpen] = useState(false);
  const [inviteModalOpen, setInviteModalOpen] = useState(false);
  const [connectInviteOpen, setConnectInviteOpen] = useState(false);

  const [probeResult, setProbeResult] = useState<NetworkProbeResult | null>(null);
  const [probingNetwork, setProbingNetwork] = useState(false);
  const [toastMessage, setToastMessage] = useState<string | null>(null);

  const bootedRef = useRef(false);

  const pushToast = useCallback((msg: string) => {
    setToastMessage(msg);
  }, []);

  useEffect(() => {
    if (!toastMessage) return;
    const id = window.setTimeout(() => setToastMessage(null), 2600);
    return () => window.clearTimeout(id);
  }, [toastMessage]);

  const startQr = useCallback(async () => {
    setLocalError(null);
    try {
      const snap = await aetherApi.startLoginQr();
      setState(snap);
    } catch (e) {
      setLocalError(String(e));
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    aetherApi
      .onStateUpdated((snap) => {
        setState(snap);
        if (snap.signed_in) {
          setBootChecking(false);
          setLocalError(null);
          setBusyAction(null);
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    aetherApi
      .listDisplays()
      .then(setDisplays)
      .catch(() => {});

    if (!bootedRef.current) {
      bootedRef.current = true;
      (async () => {
        try {
          const snap = await aetherApi.getState();
          setState(snap);
          if (!snap.signed_in) {
            const restored = await aetherApi.restoreSession();
            if (restored) {
              const latest = await aetherApi.getState();
              setState(latest);
            } else {
              await startQr();
            }
          }
        } catch (e) {
          setLocalError(String(e));
        } finally {
          setBootChecking(false);
        }
      })();
    }

    return () => {
      if (unlisten) unlisten();
    };
  }, [startQr]);

  useEffect(() => {
    if (state.signed_in && activeNav === "invites") {
      aetherApi.listInvites().catch(() => {});
    }
  }, [state.signed_in, activeNav]);

  // Window controls (Tauri v2 frameless titlebar)
  const handleMinimize = () => {
    getCurrentWindow().minimize().catch(() => {});
  };
  const handleToggleMaximize = () => {
    getCurrentWindow().toggleMaximize().catch(() => {});
  };
  const handleCloseWindow = () => {
    getCurrentWindow().close().catch(() => {});
  };

  const handleGoogleLogin = async () => {
    setLocalError(null);
    setBusyAction("google");
    try {
      await aetherApi.startGoogleLogin();
    } catch (e) {
      setLocalError(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCancelGoogleLogin = async () => {
    setLocalError(null);
    await aetherApi.cancelGoogleLogin();
  };

  const handleDevLogin = async () => {
    setLocalError(null);
    setBusyAction("dev");
    try {
      await aetherApi.devLogin();
    } catch (e) {
      setLocalError(String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSignOut = async () => {
    setLocalError(null);
    await aetherApi.signOut();
    await startQr();
  };

  const handleRefreshDevices = async () => {
    setRefreshing(true);
    try {
      await aetherApi.refreshDevices();
      pushToast("Đã cập nhật danh sách máy tính");
    } catch (e) {
      pushToast(String(e));
    } finally {
      window.setTimeout(() => setRefreshing(false), 350);
    }
  };

  const handleUpdateSettings = async (
    payload: UpdateSettingsPayload,
    toastLabel?: string,
  ) => {
    try {
      const snap = await aetherApi.updateSettings(payload);
      setState(snap);
      if (toastLabel) pushToast(toastLabel);
      if (!snap.signed_in && payload.signal_url) {
        await startQr();
      }
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleToggleHost = async () => {
    try {
      const next = !state.host_running;
      const snap = await aetherApi.toggleHost(next);
      setState(snap);
      pushToast(next ? "Host đã sẵn sàng nhận kết nối" : "Đã tạm tắt dịch vụ Host");
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleRegeneratePin = async () => {
    try {
      await aetherApi.regenerateLanPin();
      pushToast("Đã tạo mã PIN LAN 6 số mới");
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleProbeNetwork = async () => {
    setProbingNetwork(true);
    try {
      const res = await aetherApi.probeNetworkQuality();
      setProbeResult(res);
      pushToast(`Đường truyền ${res.grade} · Gợi ý ${res.recommended_bitrate_mbps} Mbps`);
    } catch (e) {
      pushToast(String(e));
    } finally {
      setProbingNetwork(false);
    }
  };

  const handleCreatePairQr = useCallback(async () => {
    await aetherApi.createPairQr();
  }, []);

  const handleCreateInvite = async (payload: InvitePermissionsPayload) => {
    try {
      await aetherApi.createInvite(payload);
      await aetherApi.listInvites().catch(() => {});
      pushToast("Đã tạo mã mời mới");
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleRevokeInvite = async (inviteCode: string) => {
    try {
      await aetherApi.revokeInvite(inviteCode);
      await aetherApi.listInvites().catch(() => {});
      pushToast(`Đã thu hồi mã ${inviteCode}`);
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleRemoveTrustedDevice = async (deviceId: string) => {
    try {
      await aetherApi.removeTrustedDevice(deviceId);
      pushToast(`Đã gỡ thiết bị tin cậy ${deviceId}`);
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleConnectDevice = async (device: DeviceRecord) => {
    try {
      await aetherApi.connectDevice(
        device.device_id,
        device.device_name || device.device_id,
      );
      pushToast(`Đang mở phiên kết nối tới ${device.device_name || device.device_id}`);
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleConnectWithInvite = async (hostDeviceId: string, inviteCode: string) => {
    try {
      await aetherApi.connectDevice(hostDeviceId, hostDeviceId, inviteCode);
      pushToast(`Đang kết nối bằng mã mời tới ${hostDeviceId}`);
    } catch (e) {
      pushToast(String(e));
    }
  };

  const handleDisconnectClient = async () => {
    await aetherApi.disconnectClient();
    pushToast("Đã ngắt kết nối phiên Client");
  };

  const [onboardingBusy, setOnboardingBusy] = useState(false);
  const [onboardingError, setOnboardingError] = useState<string | null>(null);

  const handleSetupAutomaticSystem = async () => {
    setOnboardingError(null);
    setOnboardingBusy(true);
    try {
      await invoke("setup_automatic_system");
      pushToast("Đã bật chế độ tự động (Service SYSTEM + Auto-start Admin)");
    } catch (err) {
      setOnboardingError(err instanceof Error ? err.message : String(err));
    } finally {
      setOnboardingBusy(false);
    }
  };

  const handleDismissOnboarding = async () => {
    try {
      await invoke("dismiss_system_onboarding");
    } catch {
      // ignore
    }
  };

  const handleDisconnectSession = async (sessionId: number) => {
    await aetherApi.disconnectActiveSession(sessionId);
    pushToast("Đã ngắt kết nối phiên hiện tại");
  };

  const handleRespondApproval = async (
    requestId: number,
    allow: boolean,
    remember: boolean,
  ) => {
    await aetherApi.respondApproval(requestId, allow, remember);
  };

  // Filter out this machine's UI control ID and separate Hosts vs Controllers
  const remoteDevices = useMemo(
    () =>
      state.devices.filter(
        (d) =>
          d.device_id !== state.device_id &&
          d.device_id !== `${state.device_id}-ui` &&
          d.device_id !== `${state.device_id}-client`,
      ),
    [state.devices, state.device_id],
  );

  const connectableHosts = useMemo(
    () => remoteDevices.filter((d) => d.is_host),
    [remoteDevices],
  );

  const pairedControllers = useMemo(
    () => remoteDevices.filter((d) => !d.is_host),
    [remoteDevices],
  );

  const filteredDevices = useMemo(() => {
    const base = deviceFilter === "hosts" ? connectableHosts : remoteDevices;
    const q = searchQuery.trim().toLowerCase();
    if (!q) return base;
    return base.filter(
      (d) =>
        d.device_name.toLowerCase().includes(q) ||
        d.device_id.toLowerCase().includes(q),
    );
  }, [connectableHosts, remoteDevices, deviceFilter, searchQuery]);

  const userDisplayName =
    state.user_email?.split("@")[0] || state.user_sub || "Tài khoản Aether";
  const userSubLabel = state.user_email || `Phiên ${state.auth_mode}`;
  const initials = userDisplayName.slice(0, 2).toUpperCase();

  return (
    <MotionConfig reducedMotion="user">
      <div className="h-screen w-screen overflow-hidden bg-[#0B0C0F] text-[#ECEEF2] flex flex-col border border-white/[0.06]">
        {/* Custom Frameless Tauri Windows Titlebar */}
        <header
          data-tauri-drag-region
          className="h-10 shrink-0 bg-[#0E1015] border-b border-white/[0.06] px-4 flex items-center justify-between select-none"
        >
          <div data-tauri-drag-region className="flex items-center gap-2.5">
            <BrandMark size={20} />
            <span
              data-tauri-drag-region
              className="font-display text-xs font-semibold tracking-tight text-[#D8DCE6] whitespace-nowrap"
            >
              Aether
            </span>
          </div>

          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={handleMinimize}
              className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
              aria-label="Thu nhỏ cửa sổ"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={handleToggleMaximize}
              className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
              aria-label="Phóng to cửa sổ"
            >
              <Square className="h-3 w-3" />
            </button>
            <button
              type="button"
              onClick={handleCloseWindow}
              className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-[#F87171]/18 hover:text-[#FCA5A5] transition-colors"
              aria-label={
                state.minimize_to_tray
                  ? "Thu gọn xuống khay hệ thống"
                  : "Đóng ứng dụng"
              }
              title={
                state.minimize_to_tray
                  ? "Thu gọn xuống khay hệ thống"
                  : "Đóng ứng dụng"
              }
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </header>

        {/* Body: LoadingScreen -> AuthScreen OR 4-Tab Desktop Workspace */}
        {bootChecking && !state.signed_in ? (
          <div className="flex-1 flex flex-col items-center justify-center gap-5 bg-[#0B0C0F] select-none">
            <motion.div
              initial={{ opacity: 0, scale: 0.94 }}
              animate={{ opacity: 1, scale: 1 }}
              transition={{ duration: 0.25, ease: EASE_SMOOTH }}
              className="flex flex-col items-center gap-4"
            >
              <div className="relative flex h-14 w-14 items-center justify-center rounded-2xl bg-[#141720] border border-white/[0.08] shadow-lg">
                <BrandMark size={30} />
              </div>
              <div className="flex flex-col items-center gap-1.5">
                <span className="text-[15px] font-semibold tracking-tight text-[#F4F6FA]">
                  Aether
                </span>
                <span className="flex items-center gap-2 text-[12.5px] text-[#8B90A0]">
                  <span
                    className="h-3.5 w-3.5 rounded-full border-2 border-[#6B8AFF]/25 border-t-[#6B8AFF] animate-spin"
                    aria-hidden="true"
                  />
                  Đang kiểm tra phiên đăng nhập…
                </span>
              </div>
            </motion.div>
          </div>
        ) : !state.signed_in ? (
          <AuthScreen
            state={state}
            busyAction={busyAction}
            errorMessage={localError}
            onRefreshLoginQr={startQr}
            onGoogleLogin={handleGoogleLogin}
            onCancelGoogleLogin={handleCancelGoogleLogin}
            onDevLogin={handleDevLogin}
            onOpenServerConfig={async (signal_url, stun_url) => {
              await handleUpdateSettings({ signal_url, stun_url }, "Đã lưu địa chỉ máy chủ");
            }}
          />
        ) : (
          <div className="flex-1 flex min-h-0">
            {/* Left Navigation Sidebar (236px) */}
            <aside className="w-[236px] shrink-0 bg-[#101217] border-r border-white/[0.06] flex flex-col justify-between p-3.5">
              <nav className="space-y-1" aria-label="Điều hướng chính">
                <button
                  type="button"
                  onClick={() => setActiveNav("client")}
                  className={`relative cursor-pointer w-full flex items-center justify-between rounded-xl px-3.5 py-2.5 text-[13.5px] font-medium transition-colors whitespace-nowrap ${
                    activeNav === "client"
                      ? "text-[#F4F6FA]"
                      : "text-[#8B90A0] hover:bg-white/[0.03] hover:text-[#D8DCE6]"
                  }`}
                >
                  {activeNav === "client" && (
                    <motion.span
                      layoutId="sidebar-active-pill"
                      transition={SPRING_SNAPPY}
                      className="absolute inset-0 rounded-xl bg-[#1A1D26]"
                      aria-hidden="true"
                    />
                  )}
                  <span className="relative z-10 flex items-center gap-3">
                    <Monitor className="h-4 w-4" strokeWidth={1.8} />
                    Kết nối
                  </span>
                  <span className="relative z-10 font-mono text-[11px] text-[#6E7485] tabular-nums">
                    {connectableHosts.length}
                  </span>
                </button>

                <button
                  type="button"
                  onClick={() => setActiveNav("host")}
                  className={`relative cursor-pointer w-full flex items-center justify-between rounded-xl px-3.5 py-2.5 text-[13.5px] font-medium transition-colors whitespace-nowrap ${
                    activeNav === "host"
                      ? "text-[#F4F6FA]"
                      : "text-[#8B90A0] hover:bg-white/[0.03] hover:text-[#D8DCE6]"
                  }`}
                >
                  {activeNav === "host" && (
                    <motion.span
                      layoutId="sidebar-active-pill"
                      transition={SPRING_SNAPPY}
                      className="absolute inset-0 rounded-xl bg-[#1A1D26]"
                      aria-hidden="true"
                    />
                  )}
                  <span className="relative z-10 flex items-center gap-3">
                    <Server className="h-4 w-4" strokeWidth={1.8} />
                    Quản lý Host
                  </span>
                  <span
                    className={`relative z-10 h-2 w-2 rounded-full transition-colors ${
                      state.active_session
                        ? "bg-[#6B8AFF]"
                        : state.host_running && state.device_mode !== "client"
                        ? "bg-[#34D399]"
                        : "bg-[#4B5163]"
                    }`}
                  />
                </button>

                <button
                  type="button"
                  onClick={() => setActiveNav("invites")}
                  className={`relative cursor-pointer w-full flex items-center justify-between rounded-xl px-3.5 py-2.5 text-[13.5px] font-medium transition-colors whitespace-nowrap ${
                    activeNav === "invites"
                      ? "text-[#F4F6FA]"
                      : "text-[#8B90A0] hover:bg-white/[0.03] hover:text-[#D8DCE6]"
                  }`}
                >
                  {activeNav === "invites" && (
                    <motion.span
                      layoutId="sidebar-active-pill"
                      transition={SPRING_SNAPPY}
                      className="absolute inset-0 rounded-xl bg-[#1A1D26]"
                      aria-hidden="true"
                    />
                  )}
                  <span className="relative z-10 flex items-center gap-3">
                    <Users className="h-4 w-4" strokeWidth={1.8} />
                    Mời bạn bè
                  </span>
                  {state.invites.length > 0 && (
                    <span className="relative z-10 font-mono text-[11px] text-[#6E7485] tabular-nums">
                      {state.invites.length}
                    </span>
                  )}
                </button>

                <button
                  type="button"
                  onClick={() => setActiveNav("settings")}
                  className={`relative cursor-pointer w-full flex items-center justify-between rounded-xl px-3.5 py-2.5 text-[13.5px] font-medium transition-colors whitespace-nowrap ${
                    activeNav === "settings"
                      ? "text-[#F4F6FA]"
                      : "text-[#8B90A0] hover:bg-white/[0.03] hover:text-[#D8DCE6]"
                  }`}
                >
                  {activeNav === "settings" && (
                    <motion.span
                      layoutId="sidebar-active-pill"
                      transition={SPRING_SNAPPY}
                      className="absolute inset-0 rounded-xl bg-[#1A1D26]"
                      aria-hidden="true"
                    />
                  )}
                  <span className="relative z-10 flex items-center gap-3">
                    <SlidersHorizontal className="h-4 w-4" strokeWidth={1.8} />
                    Cài đặt
                  </span>
                </button>
              </nav>

              {/* Bottom Profile */}
              <div className="pt-2.5 border-t border-white/[0.06] space-y-2">
                <div className="flex items-center justify-between gap-2 px-2 py-1.5">
                  <div className="flex items-center gap-2.5 min-w-0">
                    <div className="h-8 w-8 rounded-full bg-[#1E222E] border border-white/[0.08] flex items-center justify-center text-xs font-semibold text-[#ECEEF2] shrink-0">
                      {initials}
                    </div>
                    <div className="min-w-0">
                      <div className="text-xs font-medium text-[#ECEEF2] truncate">
                        {userDisplayName}
                      </div>
                      <div className="text-[11px] text-[#7E8496] truncate">
                        {userSubLabel}
                      </div>
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={handleSignOut}
                    className="cursor-pointer rounded-lg p-1.5 text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors shrink-0"
                    aria-label="Đăng xuất"
                    title="Đăng xuất"
                  >
                    <LogOut className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            </aside>

            {/* Main Scroll Area */}
            <main className="flex-1 overflow-y-auto [scrollbar-gutter:stable]">
              <div className="max-w-[1060px] mx-auto px-6 sm:px-8 py-7">
                <AnimatePresence mode="wait">
                  {activeNav === "client" && (
                    <motion.div
                      key="view-client"
                      variants={viewTransitionVariants}
                      initial="hidden"
                      animate="visible"
                      exit="exit"
                      className="space-y-6"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-4">
                        <div>
                          <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
                            Kết nối máy tính
                          </h1>
                          <p className="mt-1 text-xs text-[#8B90A0]">
                            {connectableHosts.length} máy Host đang trực tuyến và sẵn sàng truyền phát
                          </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-2 shrink-0">
                          <button
                            type="button"
                            onClick={() => setConnectInviteOpen(true)}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                          >
                            <UserPlus className="h-3.5 w-3.5 text-[#8B90A0]" />
                            Nhập mã mời
                          </button>
                          <button
                            type="button"
                            onClick={() => setPairModalOpen(true)}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                          >
                            <QrCode className="h-3.5 w-3.5 text-[#8B90A0]" />
                            Ghép thiết bị
                          </button>
                          <button
                            type="button"
                            onClick={handleRefreshDevices}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                            aria-label="Làm mới danh sách máy tính"
                          >
                            <RefreshCw
                              className={`h-3.5 w-3.5 text-[#8B90A0] ${
                                refreshing ? "animate-spin" : ""
                              }`}
                            />
                            Làm mới
                          </button>
                        </div>
                      </div>

                      {/* Active Client Session Strip */}
                      {state.client_session && (
                        <div className="rounded-2xl bg-[#161B2B] border border-[#6B8AFF]/30 px-5 py-3.5 flex flex-wrap items-center justify-between gap-3">
                          <div className="text-xs">
                            <span className="text-[#8B90A0]">Đang điều khiển máy tính: </span>
                            <span className="font-semibold text-[#F4F6FA]">
                              {state.client_session.target_device_name}
                            </span>
                          </div>
                          <button
                            type="button"
                            onClick={handleDisconnectClient}
                            className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#F87171]/15 hover:bg-[#F87171]/25 border border-[#F87171]/30 px-3.5 py-1.5 text-xs font-medium text-[#FCA5A5]"
                          >
                            <PhoneOff className="h-3.5 w-3.5" />
                            Ngắt kết nối
                          </button>
                        </div>
                      )}

                      {/* Filter & Search Bar */}
                      <div className="flex flex-wrap items-center justify-between gap-3">
                        <SegmentedControl<DeviceFilter>
                          ariaLabel="Lọc danh sách máy tính"
                          value={deviceFilter}
                          onChange={setDeviceFilter}
                          options={[
                            { value: "all", label: `Tất cả (${remoteDevices.length})` },
                            { value: "hosts", label: `Máy Host (${connectableHosts.length})` },
                          ]}
                        />

                        <div className="relative w-full sm:w-64">
                          <Search className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-[#6E7485]" />
                          <input
                            type="text"
                            value={searchQuery}
                            onChange={(e) => setSearchQuery(e.target.value)}
                            placeholder="Tìm theo tên hoặc mã máy…"
                            aria-label="Tìm kiếm máy tính"
                            className="w-full rounded-xl bg-[#13151B] border border-white/[0.06] focus:border-[#6B8AFF]/70 pl-9 pr-3 py-2 text-xs text-[#ECEEF2] placeholder:text-[#6E7485] focus:outline-none transition-colors"
                          />
                        </div>
                      </div>

                      {refreshing ? (
                        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
                          {[1, 2, 3].map((n) => (
                            <div
                              key={n}
                              className="h-[268px] rounded-2xl bg-[#13151B] border border-white/[0.05] animate-pulse"
                            />
                          ))}
                        </div>
                      ) : filteredDevices.length === 0 ? (
                        <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] px-6 py-12 text-center space-y-2.5">
                          <p className="text-sm text-[#AEB4C4]">
                            Chưa thấy máy tính nào đang trực tuyến
                          </p>
                          <p className="text-xs text-[#7E8496] max-w-sm mx-auto">
                            Đăng nhập cùng tài khoản Google trên máy tính khác, hoặc dùng nút Nhập mã mời để kết nối tới máy bạn bè.
                          </p>
                          <div className="pt-2 flex items-center justify-center gap-2">
                            <button
                              type="button"
                              onClick={handleRefreshDevices}
                              className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#1C202B] hover:bg-[#252A38] border border-white/[0.08] px-4 py-2 text-xs font-medium text-[#ECEEF2]"
                            >
                              <RefreshCw className="h-3.5 w-3.5" />
                              Làm mới
                            </button>
                          </div>
                        </div>
                      ) : (
                        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
                          <AnimatePresence initial={false}>
                            {filteredDevices.map((device, index) => (
                              <DeviceCard
                                key={device.device_id}
                                device={device}
                                index={index}
                                appMode={state.device_mode}
                                isConnectedTarget={
                                  state.client_session?.target_device_id === device.device_id
                                }
                                onConnect={handleConnectDevice}
                                onDisconnect={handleDisconnectClient}
                              />
                            ))}
                          </AnimatePresence>
                        </div>
                      )}
                    </motion.div>
                  )}

                  {activeNav === "host" && (
                    <motion.div
                      key="view-host"
                      variants={viewTransitionVariants}
                      initial="hidden"
                      animate="visible"
                      exit="exit"
                      className="space-y-7"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-4">
                        <div>
                          <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
                            Quản lý Host
                          </h1>
                          <p className="mt-1 text-xs text-[#8B90A0]">
                            Điều khiển tiến trình phát hình và phiên truy cập vào máy {state.device_name}
                          </p>
                        </div>

                        <div className="flex items-center gap-2 shrink-0">
                          <button
                            type="button"
                            onClick={() => setPinModalOpen(true)}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                          >
                            <KeyRound className="h-3.5 w-3.5 text-[#A5B8FF]" />
                            Pair PIN
                          </button>

                          <button
                            type="button"
                            onClick={() => setPairModalOpen(true)}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                          >
                            <QrCode className="h-3.5 w-3.5 text-[#8B90A0]" />
                            Ghép điện thoại
                          </button>

                          <button
                            type="button"
                            onClick={() => {
                              setInviteModalOpen(true);
                              aetherApi.listInvites().catch(() => {});
                            }}
                            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
                          >
                            <UserPlus className="h-3.5 w-3.5 text-[#8B90A0]" />
                            Mời bạn bè
                          </button>
                        </div>
                      </div>

                      <HostStatusBanner
                        state={state}
                        displays={displays}
                        onToggleHost={handleToggleHost}
                        onDisconnectSession={handleDisconnectSession}
                        onTogglePrivacyBlank={() =>
                          handleUpdateSettings(
                            {
                              stream_settings: {
                                ...state.stream_settings,
                                privacy_blank_monitors:
                                  !(state.stream_settings.privacy_blank_monitors ?? false),
                              },
                            },
                            "Đã cập nhật ẩn màn hình riêng tư",
                          )
                        }
                        onToggleHostAudio={() =>
                          handleUpdateSettings(
                            {
                              stream_settings: {
                                ...state.stream_settings,
                                audio_enabled:
                                  !(state.stream_settings.audio_enabled ?? true),
                              },
                            },
                            "Đã cập nhật truyền âm thanh",
                          )
                        }
                      />

                      {/* Paired Controller Devices */}
                      <section className="space-y-3.5">
                        <div className="flex items-center justify-between gap-3">
                          <div>
                            <h2 className="text-sm font-semibold text-[#E4E7F0]">
                              Thiết bị điều khiển đã ghép nối
                            </h2>
                            <p className="mt-0.5 text-xs text-[#7E8496]">
                              Điện thoại và thiết bị di động có quyền kết nối nhanh vào Host này
                            </p>
                          </div>
                          <span className="font-mono text-xs text-[#6E7485] tabular-nums">
                            {pairedControllers.length} thiết bị
                          </span>
                        </div>

                        {pairedControllers.length === 0 ? (
                          <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] px-6 py-8 flex flex-col sm:flex-row items-center justify-between gap-4">
                            <div className="space-y-1 text-center sm:text-left">
                              <p className="text-sm text-[#AEB4C4]">
                                Chưa có thiết bị điều khiển nào trực tuyến
                              </p>
                              <p className="text-xs text-[#7E8496]">
                                Quét mã QR từ ứng dụng Aether Android để liên kết điện thoại của bạn.
                              </p>
                            </div>
                            <button
                              type="button"
                              onClick={() => setPairModalOpen(true)}
                              className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#1D2231] hover:bg-[#6B8AFF] text-[#ECEEF2] hover:text-[#0B0C0F] px-4 py-2 text-xs font-semibold transition-colors whitespace-nowrap shrink-0"
                            >
                              <QrCode className="h-3.5 w-3.5" />
                              Ghép điện thoại
                            </button>
                          </div>
                        ) : (
                          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                            {pairedControllers.map((device) => (
                              <div
                                key={device.device_id}
                                className="flex items-center justify-between gap-4 rounded-2xl bg-[#13151B] border border-white/[0.06] px-4 py-3.5"
                              >
                                <div className="flex items-center gap-3.5 min-w-0">
                                  <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[#1A1D26] text-[#8CA6FF]">
                                    <Smartphone className="h-4 w-4" strokeWidth={1.8} />
                                  </div>
                                  <div className="min-w-0">
                                    <div className="flex items-center gap-2">
                                      <span className="text-sm font-medium text-[#F4F6FA] truncate">
                                        {device.device_name || device.device_id}
                                      </span>
                                      <span className="h-1.5 w-1.5 rounded-full shrink-0 bg-[#34D399]" />
                                    </div>
                                    <div className="mt-0.5 text-xs text-[#8B90A0] font-mono truncate">
                                      {device.device_id}
                                    </div>
                                  </div>
                                </div>
                                <span className="text-xs text-[#6EE7B7] shrink-0">
                                  Trực tuyến
                                </span>
                              </div>
                            ))}
                          </div>
                        )}
                      </section>
                    </motion.div>
                  )}

                  {activeNav === "invites" && (
                    <motion.div
                      key="view-invites"
                      variants={viewTransitionVariants}
                      initial="hidden"
                      animate="visible"
                      exit="exit"
                    >
                      <CoopInvitesView
                        invites={state.invites}
                        onOpenInviteModal={() => setInviteModalOpen(true)}
                        onRevokeInvite={handleRevokeInvite}
                      />
                    </motion.div>
                  )}

                  {activeNav === "settings" && (
                    <motion.div
                      key="view-settings"
                      variants={viewTransitionVariants}
                      initial="hidden"
                      animate="visible"
                      exit="exit"
                    >
                      <SettingsView
                        state={state}
                        displays={displays}
                        probeResult={probeResult}
                        probingNetwork={probingNetwork}
                        onProbeNetwork={handleProbeNetwork}
                        onUpdateSettings={handleUpdateSettings}
                        onRemoveTrustedDevice={handleRemoveTrustedDevice}
                        onRegeneratePin={handleRegeneratePin}
                      />
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </main>
          </div>
        )}

        {/* Calm Toast Feedback */}
        <AnimatePresence>
          {toastMessage && (
            <motion.div
              key={toastMessage}
              role="status"
              aria-live="polite"
              initial={{ opacity: 0, y: 12, scale: 0.96 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 8, scale: 0.96 }}
              transition={{ duration: 0.18, ease: EASE_SMOOTH }}
              className="fixed bottom-5 right-5 z-40 rounded-xl bg-[#1A1D27] border border-white/[0.1] px-4 py-2.5 text-xs text-[#ECEEF2] shadow-xl"
            >
              {toastMessage}
            </motion.div>
          )}
        </AnimatePresence>

        {/* Modals */}
        <PairQrModal
          open={pairModalOpen}
          machineName={state.device_name}
          pairQr={state.pair_qr}
          onGenerate={handleCreatePairQr}
          onClose={() => {
            setPairModalOpen(false);
            aetherApi.clearPairQr().catch(() => {});
          }}
        />

        <LanPinModal
          open={pinModalOpen}
          enabled={state.direct_lan_enabled}
          pin={state.host_lan_pin}
          onToggleEnabled={(direct_lan_enabled) =>
            handleUpdateSettings({ direct_lan_enabled }, "Đã cập nhật bảo vệ PIN LAN")
          }
          onRegenerate={handleRegeneratePin}
          onClose={() => setPinModalOpen(false)}
        />

        <InviteModal
          open={inviteModalOpen}
          inviteCode={state.last_invite_code}
          invites={state.invites}
          onCreateInvite={handleCreateInvite}
          onRevokeInvite={handleRevokeInvite}
          onClose={() => setInviteModalOpen(false)}
        />

        <ConnectInviteModal
          open={connectInviteOpen}
          onClose={() => setConnectInviteOpen(false)}
          onConnect={handleConnectWithInvite}
        />

        <ApprovalModal
          approval={state.pending_approval}
          onRespond={handleRespondApproval}
        />

        {/* One-time first-launch automatic system setup prompt */}
        <AnimatePresence>
          {!state.onboarding_system_prompted && !state.service_running && (
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
            >
              <motion.div
                initial={{ opacity: 0, scale: 0.96, y: 8 }}
                animate={{ opacity: 1, scale: 1, y: 0 }}
                exit={{ opacity: 0, scale: 0.96, y: 8 }}
                transition={{ duration: 0.2, ease: EASE_SMOOTH }}
                className="w-full max-w-md rounded-2xl bg-[#13151C] border border-white/[0.1] p-6 shadow-2xl"
              >
                <div className="flex items-center gap-3">
                  <div className="w-10 h-10 rounded-xl bg-emerald-500/15 border border-emerald-400/25 flex items-center justify-center text-emerald-300">
                    <Shield className="w-5 h-5" />
                  </div>
                  <div>
                    <h2 className="text-base font-semibold text-[#F4F6FA]">
                      Thiết lập tự động một lần
                    </h2>
                    <p className="text-xs text-[#8B90A0]">
                      Chỉ hỏi duy nhất lần mở đầu tiên
                    </p>
                  </div>
                </div>
                <p className="mt-4 text-xs leading-relaxed text-[#C2C7D6]">
                  Bật dịch vụ hệ thống (<span className="text-[#F4F6FA] font-medium">Service SYSTEM</span>) và tự khởi động cùng Windows với quyền Admin để các lần sau mọi thứ chạy hoàn toàn tự động:
                </p>
                <ul className="mt-3 space-y-1.5 text-xs text-[#A3A9BC]">
                  <li>• Tự chạy ngay khi bật máy (kể cả chưa mở khóa Windows)</li>
                  <li>• Capture & điều khiển được UAC, Lock Screen và app Admin</li>
                  <li>• Tự động đồng bộ & khôi phục kết nối, không cần bấm lại</li>
                </ul>
                {onboardingError && (
                  <p className="mt-3 text-xs text-rose-400">{onboardingError}</p>
                )}
                <div className="mt-6 flex items-center justify-end gap-2.5">
                  <button
                    type="button"
                    disabled={onboardingBusy}
                    onClick={handleDismissOnboarding}
                    className="rounded-xl px-4 py-2 text-xs font-medium text-[#A3A9BC] hover:text-[#F4F6FA] hover:bg-white/5 transition-colors cursor-pointer"
                  >
                    Để sau
                  </button>
                  <button
                    type="button"
                    disabled={onboardingBusy}
                    onClick={handleSetupAutomaticSystem}
                    className="inline-flex items-center gap-2 rounded-xl bg-emerald-500/20 hover:bg-emerald-500/30 disabled:opacity-50 border border-emerald-400/35 px-4 py-2 text-xs font-medium text-emerald-200 transition-colors cursor-pointer"
                  >
                    {onboardingBusy ? (
                      <RefreshCw className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Shield className="w-3.5 h-3.5" />
                    )}
                    <span>Bật tự động</span>
                  </button>
                </div>
              </motion.div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </MotionConfig>
  );
};
