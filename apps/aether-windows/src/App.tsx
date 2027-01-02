import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, MotionConfig, motion } from "motion/react";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
import { BrandMark } from "./components/UiPrimitives";
import { TitleBar } from "./components/TitleBar";
import { AppSidebar } from "./components/AppSidebar";
import { ClientWorkspace, type DeviceFilter } from "./components/ClientWorkspace";
import { HostWorkspace } from "./components/HostWorkspace";
import { SystemOnboardingModal } from "./components/SystemOnboardingModal";
import { AuthScreen } from "./screens/AuthScreen";
import { PairQrModal } from "./components/PairQrModal";
import { LanPinModal } from "./components/LanPinModal";
import { InviteModal } from "./components/InviteModal";
import { ApprovalModal } from "./components/ApprovalModal";
import { ConnectInviteModal } from "./components/ConnectInviteModal";
import { UpdateBanner } from "./components/UpdateBanner";
import { SettingsView } from "./components/SettingsView";
import { CoopInvitesView } from "./components/CoopInvitesView";
import { EASE_SMOOTH, viewTransitionVariants } from "./lib/motion";
import { isMacOS } from "./lib/platform";
import { INITIAL_STATE } from "./lib/initialState";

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
  const [onboardingBusy, setOnboardingBusy] = useState(false);
  const [onboardingError, setOnboardingError] = useState<string | null>(null);
  const bootedRef = useRef(false);

  const pushToast = useCallback((msg: string) => setToastMessage(msg), []);
  useEffect(() => {
    if (!toastMessage) return;
    const id = window.setTimeout(() => setToastMessage(null), 2600);
    return () => window.clearTimeout(id);
  }, [toastMessage]);

  const startQr = useCallback(async () => {
    setLocalError(null);
    try { setState(await aetherApi.startLoginQr()); } catch (e) { setLocalError(String(e)); }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    aetherApi.onStateUpdated((snap) => {
      setState(snap);
      if (snap.signed_in) { setBootChecking(false); setLocalError(null); setBusyAction(null); }
    }).then((fn) => { unlisten = fn; }).catch(() => {});
    aetherApi.listDisplays().then(setDisplays).catch(() => {});

    if (!bootedRef.current) {
      bootedRef.current = true;
      (async () => {
        try {
          const snap = await aetherApi.getState();
          setState(snap);
          if (!snap.signed_in) {
            if (await aetherApi.restoreSession()) setState(await aetherApi.getState());
            else await startQr();
          }
        } catch (e) { setLocalError(String(e)); } finally { setBootChecking(false); }
      })();
    }
    return () => { if (unlisten) unlisten(); };
  }, [startQr]);

  useEffect(() => {
    if (state.signed_in && activeNav === "invites") aetherApi.listInvites().catch(() => {});
  }, [state.signed_in, activeNav]);

  const handleUpdateSettings = async (payload: UpdateSettingsPayload, toastLabel?: string) => {
    try {
      const snap = await aetherApi.updateSettings(payload);
      setState(snap);
      if (toastLabel) pushToast(toastLabel);
      if (!snap.signed_in && payload.signal_url) await startQr();
    } catch (e) { pushToast(String(e)); }
  };

  const remoteDevices = useMemo(
    () => state.devices.filter((d) =>
      d.device_id !== state.device_id &&
      d.device_id !== `${state.device_id}-ui` &&
      d.device_id !== `${state.device_id}-client`,
    ),
    [state.devices, state.device_id],
  );
  const connectableHosts = useMemo(() => remoteDevices.filter((d) => d.is_host), [remoteDevices]);
  const pairedControllers = useMemo(() => remoteDevices.filter((d) => !d.is_host), [remoteDevices]);
  const filteredDevices = useMemo(() => {
    const base = deviceFilter === "hosts" ? connectableHosts : remoteDevices;
    const q = searchQuery.trim().toLowerCase();
    return q ? base.filter((d) => d.device_name.toLowerCase().includes(q) || d.device_id.toLowerCase().includes(q)) : base;
  }, [connectableHosts, remoteDevices, deviceFilter, searchQuery]);

  const userDisplayName = state.user_email?.split("@")[0] || state.user_sub || "Tài khoản Aether";
  const userSubLabel = state.user_email || `Phiên ${state.auth_mode}`;
  const initials = userDisplayName.slice(0, 2).toUpperCase();

  return (
    <MotionConfig reducedMotion="user">
      <div className={`h-screen w-screen overflow-hidden bg-[#0B0C0F] text-[#ECEEF2] flex flex-col ${isMacOS ? "" : "border border-white/[0.06]"}`}>
        <TitleBar
          minimizeToTray={state.minimize_to_tray}
          onMinimize={() => getCurrentWindow().minimize().catch(() => {})}
          onToggleMaximize={() => getCurrentWindow().toggleMaximize().catch(() => {})}
          onClose={() => getCurrentWindow().close().catch(() => {})}
        />

        {bootChecking && !state.signed_in ? (
          <div className="flex-1 flex flex-col items-center justify-center gap-5 bg-[#0B0C0F] select-none">
            <motion.div initial={{ opacity: 0, scale: 0.94 }} animate={{ opacity: 1, scale: 1 }} transition={{ duration: 0.25, ease: EASE_SMOOTH }} className="flex flex-col items-center gap-4">
              <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-[#141720] border border-white/[0.08] shadow-lg">
                <BrandMark size={30} />
              </div>
              <div className="flex flex-col items-center gap-1.5">
                <span className="text-[15px] font-semibold tracking-tight text-[#F4F6FA]">Aether</span>
                <span className="flex items-center gap-2 text-[12.5px] text-[#8B90A0]">
                  <span className="h-3.5 w-3.5 rounded-full border-2 border-[#6B8AFF]/25 border-t-[#6B8AFF] animate-spin" aria-hidden="true" />
                  Đang kiểm tra phiên đăng nhập…
                </span>
              </div>
            </motion.div>
          </div>
        ) : !state.signed_in ? (
          <AuthScreen
            state={state} busyAction={busyAction} errorMessage={localError} onRefreshLoginQr={startQr}
            onGoogleLogin={async () => {
              setLocalError(null); setBusyAction("google");
              try { await aetherApi.startGoogleLogin(); } catch (e) { setLocalError(String(e)); } finally { setBusyAction(null); }
            }}
            onCancelGoogleLogin={async () => { setLocalError(null); await aetherApi.cancelGoogleLogin(); }}
            onDevLogin={async () => {
              setLocalError(null); setBusyAction("dev");
              try { await aetherApi.devLogin(); } catch (e) { setLocalError(String(e)); } finally { setBusyAction(null); }
            }}
            onOpenServerConfig={async (signal_url, stun_url) => { await handleUpdateSettings({ signal_url, stun_url }, "Đã lưu địa chỉ máy chủ"); }}
          />
        ) : (
          <div className="flex-1 flex min-h-0">
            <AppSidebar
              activeNav={activeNav} onSelectNav={setActiveNav} state={state} hostCount={connectableHosts.length}
              userDisplayName={userDisplayName} userSubLabel={userSubLabel} initials={initials}
              onSignOut={async () => { setLocalError(null); await aetherApi.signOut(); await startQr(); }}
            />
            <main className="flex-1 overflow-y-auto [scrollbar-gutter:stable]">
              <div className="max-w-[1060px] mx-auto px-6 sm:px-8 py-7">
                <AnimatePresence mode="wait">
                  {activeNav === "client" && (
                    <ClientWorkspace
                      state={state} remoteDevices={remoteDevices} connectableHosts={connectableHosts}
                      filteredDevices={filteredDevices} deviceFilter={deviceFilter} searchQuery={searchQuery}
                      refreshing={refreshing} onFilterChange={setDeviceFilter} onSearchChange={setSearchQuery}
                      onOpenConnectInvite={() => setConnectInviteOpen(true)} onOpenPairModal={() => setPairModalOpen(true)}
                      onRefresh={async () => {
                        setRefreshing(true);
                        try { await aetherApi.refreshDevices(); pushToast("Đã cập nhật danh sách máy tính"); }
                        catch (e) { pushToast(String(e)); }
                        finally { window.setTimeout(() => setRefreshing(false), 350); }
                      }}
                      onConnect={async (device: DeviceRecord) => {
                        try {
                          await aetherApi.connectDevice(device.device_id, device.device_name || device.device_id);
                          pushToast(`Đang mở phiên kết nối tới ${device.device_name || device.device_id}`);
                        } catch (e) { pushToast(String(e)); }
                      }}
                      onDisconnect={async () => { await aetherApi.disconnectClient(); pushToast("Đã ngắt kết nối phiên Client"); }}
                    />
                  )}
                  {activeNav === "host" && (
                    <HostWorkspace
                      state={state} displays={displays} pairedControllers={pairedControllers}
                      onOpenPinModal={() => setPinModalOpen(true)} onOpenPairModal={() => setPairModalOpen(true)}
                      onOpenInviteModal={() => { setInviteModalOpen(true); aetherApi.listInvites().catch(() => {}); }}
                      onToggleHost={async () => {
                        try {
                          const next = !state.host_running;
                          setState(await aetherApi.toggleHost(next));
                          pushToast(next ? "Host đã sẵn sàng nhận kết nối" : "Đã tạm tắt dịch vụ Host");
                        } catch (e) { pushToast(String(e)); }
                      }}
                      onDisconnectSession={async (id) => { await aetherApi.disconnectActiveSession(id); pushToast("Đã ngắt kết nối phiên hiện tại"); }}
                      onUpdateSettings={handleUpdateSettings}
                    />
                  )}
                  {activeNav === "invites" && (
                    <motion.div key="view-invites" variants={viewTransitionVariants} initial="hidden" animate="visible" exit="exit">
                      <CoopInvitesView
                        invites={state.invites} onOpenInviteModal={() => setInviteModalOpen(true)}
                        onRevokeInvite={async (code) => {
                          try { await aetherApi.revokeInvite(code); await aetherApi.listInvites().catch(() => {}); pushToast(`Đã thu hồi mã ${code}`); }
                          catch (e) { pushToast(String(e)); }
                        }}
                      />
                    </motion.div>
                  )}
                  {activeNav === "settings" && (
                    <motion.div key="view-settings" variants={viewTransitionVariants} initial="hidden" animate="visible" exit="exit">
                      <SettingsView
                        state={state} displays={displays} probeResult={probeResult} probingNetwork={probingNetwork}
                        onProbeNetwork={async () => {
                          setProbingNetwork(true);
                          try {
                            const res = await aetherApi.probeNetworkQuality();
                            setProbeResult(res);
                            pushToast(`Đường truyền ${res.grade} · Gợi ý ${res.recommended_bitrate_mbps} Mbps`);
                          } catch (e) { pushToast(String(e)); } finally { setProbingNetwork(false); }
                        }}
                        onUpdateSettings={handleUpdateSettings}
                        onRemoveTrustedDevice={async (id) => {
                          try { await aetherApi.removeTrustedDevice(id); pushToast(`Đã gỡ thiết bị tin cậy ${id}`); }
                          catch (e) { pushToast(String(e)); }
                        }}
                        onRegeneratePin={async () => {
                          try { await aetherApi.regenerateLanPin(); pushToast("Đã tạo mã PIN LAN 6 số mới"); }
                          catch (e) { pushToast(String(e)); }
                        }}
                        onClearLogs={async () => {
                          try { await aetherApi.clearLogs(); pushToast("Đã xóa nhật ký"); }
                          catch (e) { pushToast(String(e)); }
                        }}
                      />
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </main>
          </div>
        )}

        <AnimatePresence>
          {toastMessage && (
            <motion.div key={toastMessage} role="status" aria-live="polite" initial={{ opacity: 0, y: 12, scale: 0.96 }} animate={{ opacity: 1, y: 0, scale: 1 }} exit={{ opacity: 0, y: 8, scale: 0.96 }} transition={{ duration: 0.18, ease: EASE_SMOOTH }} className="fixed bottom-5 right-5 z-40 rounded-xl bg-[#1A1D27]/95 backdrop-blur-md border border-white/[0.1] px-4 py-2.5 text-xs text-[#ECEEF2] shadow-xl">
              {toastMessage}
            </motion.div>
          )}
        </AnimatePresence>

        <PairQrModal open={pairModalOpen} machineName={state.device_name} pairQr={state.pair_qr} onGenerate={() => aetherApi.createPairQr()} onClose={() => { setPairModalOpen(false); aetherApi.clearPairQr().catch(() => {}); }} />
        <LanPinModal open={pinModalOpen} enabled={state.direct_lan_enabled} pin={state.host_lan_pin} onToggleEnabled={(v) => handleUpdateSettings({ direct_lan_enabled: v }, "Đã cập nhật bảo vệ PIN LAN")} onRegenerate={() => aetherApi.regenerateLanPin().then(() => pushToast("Đã tạo mã PIN LAN 6 số mới")).catch((e) => pushToast(String(e)))} onClose={() => setPinModalOpen(false)} />
        <InviteModal open={inviteModalOpen} inviteCode={state.last_invite_code} invites={state.invites} onCreateInvite={(p: InvitePermissionsPayload) => aetherApi.createInvite(p).then(() => aetherApi.listInvites()).then(() => pushToast("Đã tạo mã mời mới")).catch((e) => pushToast(String(e)))} onRevokeInvite={(c) => aetherApi.revokeInvite(c).then(() => aetherApi.listInvites()).then(() => pushToast(`Đã thu hồi mã ${c}`)).catch((e) => pushToast(String(e)))} onClose={() => setInviteModalOpen(false)} />
        <ConnectInviteModal open={connectInviteOpen} onClose={() => setConnectInviteOpen(false)} onConnect={(h, c) => aetherApi.connectDevice(h, h, c).then(() => pushToast(`Đang kết nối bằng mã mời tới ${h}`)).catch((e) => pushToast(String(e)))} />
        <ApprovalModal approval={state.pending_approval} onRespond={(id, a, r) => aetherApi.respondApproval(id, a, r)} />
        <UpdateBanner onToast={pushToast} />
        <SystemOnboardingModal
          open={!isMacOS && !state.onboarding_system_prompted && !state.service_running}
          busy={onboardingBusy} error={onboardingError}
          onDismiss={() => { invoke("dismiss_system_onboarding").catch(() => {}); }}
          onAccept={async () => {
            setOnboardingError(null); setOnboardingBusy(true);
            try { await invoke("setup_automatic_system"); pushToast("Đã bật chế độ tự động (Service SYSTEM + Auto-start Admin)"); }
            catch (err) { setOnboardingError(err instanceof Error ? err.message : String(err)); }
            finally { setOnboardingBusy(false); }
          }}
        />
      </div>
    </MotionConfig>
  );
};
export default App;
