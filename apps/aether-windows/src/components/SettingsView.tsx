import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AnimatePresence, motion } from "motion/react";
import {
  Activity,
  Check,
  Copy,
  Loader2,
  Monitor,
  RefreshCw,
  Shield,
  Sparkles,
  Trash2,
} from "lucide-react";
import {
  inferQualityPreset,
  QUALITY_PRESET_BITRATE_KBPS,
  type CodecOption,
  type DeviceMode,
  type DisplayInfo,
  type FpsOption,
  type HostRenderScale,
  type NetworkProbeResult,
  type QualityPreset,
  type StreamSettings,
  type UiStateSnapshot,
  type UpdateSettingsPayload,
  type VddResolution,
} from "../types/aether";
import { SegmentedControl, Switch } from "./UiPrimitives";
import { EASE_SMOOTH, SPRING_SNAPPY, viewTransitionVariants } from "../lib/motion";

type SettingsTab = "general" | "stream" | "security" | "system";

interface SettingsViewProps {
  state: UiStateSnapshot;
  displays: DisplayInfo[];
  probeResult: NetworkProbeResult | null;
  probingNetwork: boolean;
  onProbeNetwork: () => void;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
  onRemoveTrustedDevice: (deviceId: string) => void;
  onRegeneratePin: () => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  state,
  displays,
  probeResult,
  probingNetwork,
  onProbeNetwork,
  onUpdateSettings,
  onRemoveTrustedDevice,
  onRegeneratePin,
}) => {
  const [activeTab, setActiveTab] = useState<SettingsTab>("general");
  const [copiedId, setCopiedId] = useState(false);
  const [copiedPin, setCopiedPin] = useState(false);
  const [relaunchingAdmin, setRelaunchingAdmin] = useState(false);
  const [relaunchError, setRelaunchError] = useState<string | null>(null);
  const [serviceBusy, setServiceBusy] = useState(false);
  const [serviceError, setServiceError] = useState<string | null>(null);

  const handleRelaunchAsAdmin = async () => {
    setRelaunchError(null);
    setRelaunchingAdmin(true);
    try {
      await invoke("relaunch_as_admin");
    } catch (err) {
      setRelaunchError(err instanceof Error ? err.message : String(err));
      setRelaunchingAdmin(false);
    }
  };

  const handleServiceAction = async (
    command: "install_system_service" | "restart_system_service" | "uninstall_system_service",
  ) => {
    setServiceError(null);
    setServiceBusy(true);
    try {
      await invoke(command);
    } catch (err) {
      setServiceError(err instanceof Error ? err.message : String(err));
    } finally {
      setServiceBusy(false);
    }
  };

  const ss = state.stream_settings;
  const qualityPreset = inferQualityPreset(ss);
  const renderScale: HostRenderScale = ss.render_scale ?? "auto";
  const customBitrateMbps = Math.max(
    5,
    Math.min(120, Math.round((ss.max_bitrate_kbps ?? 35_000) / 1000)),
  );

  const updateStream = (patch: Partial<StreamSettings>, toastLabel?: string) => {
    onUpdateSettings(
      {
        stream_settings: {
          ...ss,
          ...patch,
        },
      },
      toastLabel ?? "Đã đồng bộ nóng cấu hình luồng phát",
    );
  };

  const handleQualityPresetChange = (preset: QualityPreset) => {
    if (preset === "auto") {
      updateStream({ quality_preset: "auto", max_bitrate_kbps: null });
    } else if (preset === "custom") {
      updateStream({
        quality_preset: "custom",
        max_bitrate_kbps: customBitrateMbps * 1000,
      });
    } else {
      updateStream({
        quality_preset: preset,
        max_bitrate_kbps: QUALITY_PRESET_BITRATE_KBPS[preset],
      });
    }
  };

  const handleApplyRecommendation = () => {
    if (!probeResult) return;
    updateStream(
      {
        quality_preset: probeResult.recommended_preset,
        max_bitrate_kbps: probeResult.recommended_bitrate_mbps * 1000,
        render_scale: probeResult.recommended_scale,
      },
      `Đã áp dụng gợi ý ${probeResult.recommended_bitrate_mbps} Mbps · Tỉ lệ ${probeResult.recommended_scale}%`,
    );
  };

  const handleCopyDeviceId = () => {
    navigator.clipboard?.writeText(state.device_id).catch(() => {});
    setCopiedId(true);
    window.setTimeout(() => setCopiedId(false), 1600);
  };

  const baseDims =
    ss.resolution === "native"
      ? { w: 2800, h: 1260 }
      : ss.resolution === "1440p"
      ? { w: 2560, h: 1440 }
      : ss.resolution === "1080p"
      ? { w: 1920, h: 1080 }
      : { w: 1280, h: 720 };

  const effectiveScale = renderScale === "auto" ? 50 : Number(renderScale);
  const streamW = Math.round((baseDims.w * effectiveScale) / 100);
  const streamH = Math.round((baseDims.h * effectiveScale) / 100);
  const pixelReductionPct = Math.round(
    (1 - (effectiveScale / 100) * (effectiveScale / 100)) * 100,
  );

  return (
    <div className="space-y-6">
      {/* Header & Category Tabs */}
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
            Cài đặt
          </h1>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Các thay đổi về luồng phát được đồng bộ nóng ngay lập tức, không cần khởi động lại Host.
          </p>
        </div>

        <SegmentedControl<SettingsTab>
          ariaLabel="Danh mục cài đặt"
          value={activeTab}
          onChange={setActiveTab}
          options={[
            { value: "general", label: "Chế độ & Màn hình" },
            { value: "stream", label: "Chất lượng luồng" },
            { value: "security", label: "Bảo mật & Tin cậy" },
            { value: "system", label: "Hệ thống" },
          ]}
        />
      </div>

      {/* Tab Panels */}
      <AnimatePresence mode="wait">
        {activeTab === "general" && (
          <motion.div
            key="tab-general"
            variants={viewTransitionVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="rounded-2xl bg-[#13151B] border border-white/[0.06] divide-y divide-white/[0.06]"
          >
            <div className="p-6 flex flex-wrap items-center justify-between gap-4">
              <div className="max-w-md">
                <div className="text-sm font-medium text-[#F4F6FA]">
                  Chế độ hoạt động của máy này
                </div>
                <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed">
                  Chọn vai trò cho máy Windows hiện tại: nhận điều khiển, đi điều khiển máy khác hoặc cả hai.
                </p>
              </div>
              <SegmentedControl<DeviceMode>
                ariaLabel="Chế độ hoạt động"
                value={state.device_mode}
                onChange={(device_mode) =>
                  onUpdateSettings({ device_mode }, "Đã cập nhật chế độ hoạt động")
                }
                options={[
                  { value: "both", label: "Cả hai" },
                  { value: "host", label: "Chỉ Host" },
                  { value: "client", label: "Chỉ Client" },
                ]}
              />
            </div>

            <div className="p-6 space-y-5">
              <div className="flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Màn hình ảo VDD
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed">
                    Tự động tạo màn hình ảo khớp độ phân giải và tần số quét thiết bị khách, tránh méo tỉ lệ khi dùng từ điện thoại.
                  </p>
                </div>
                <Switch
                  checked={ss.use_vdd}
                  onChange={(use_vdd) => updateStream({ use_vdd })}
                  ariaLabel="Bật màn hình ảo VDD"
                />
              </div>

              {ss.use_vdd ? (
                <div className="pt-4 border-t border-white/[0.05] space-y-5">
                  <div className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                      <div className="text-sm text-[#ECEEF2]">Độ phân giải màn hình ảo</div>
                      <p className="mt-0.5 text-xs text-[#7E8496]">
                        Chọn Gốc để tự động khớp đúng độ phân giải máy khách
                      </p>
                    </div>
                    <SegmentedControl<VddResolution>
                      ariaLabel="Độ phân giải VDD"
                      value={ss.resolution}
                      onChange={(resolution) => updateStream({ resolution })}
                      options={[
                        { value: "native", label: "Gốc" },
                        { value: "1440p", label: "1440p" },
                        { value: "1080p", label: "1080p" },
                        { value: "720p", label: "720p" },
                      ]}
                    />
                  </div>

                  <div className="space-y-3.5">
                    <div className="flex flex-wrap items-center justify-between gap-4">
                      <div className="max-w-md">
                        <div className="text-sm text-[#ECEEF2]">
                          Tỉ lệ luồng phát
                        </div>
                        <p className="mt-0.5 text-xs text-[#7E8496] leading-relaxed">
                          Giữ nguyên không gian màn hình Windows để cửa sổ ứng dụng không bị tràn viền, chỉ thu nhỏ khung hình trước khi truyền sang máy khách.
                        </p>
                      </div>
                      <SegmentedControl<HostRenderScale>
                        ariaLabel="Tỉ lệ luồng phát phía Host"
                        value={renderScale}
                        onChange={(render_scale) => updateStream({ render_scale })}
                        options={[
                          { value: "auto", label: "Tự động" },
                          { value: "100", label: "100%" },
                          { value: "75", label: "75%" },
                          { value: "50", label: "50%" },
                        ]}
                      />
                    </div>

                    {/* Proportional Live Preview */}
                    <div className="rounded-xl bg-[#0F1117] border border-white/[0.06] px-4 py-3.5 flex flex-wrap items-center justify-between gap-4">
                      <div className="flex items-center gap-3.5 min-w-0">
                        <div
                          className="relative h-9 w-16 shrink-0 rounded-md border border-white/[0.16] bg-[#161923] flex items-center justify-center overflow-hidden"
                          aria-hidden="true"
                        >
                          <motion.div
                            animate={{ scale: effectiveScale / 100 }}
                            transition={SPRING_SNAPPY}
                            className="h-full w-full rounded-[4px] bg-[#6B8AFF]/22 border border-[#6B8AFF]/65"
                          />
                        </div>

                        <div className="min-w-0 text-xs">
                          <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[#ECEEF2]">
                            <span className="text-[#8B90A0]">Màn hình Windows</span>
                            <span className="font-mono font-medium tabular-nums">
                              {baseDims.w} × {baseDims.h}
                            </span>
                            <span className="text-[#5C6274]" aria-hidden="true">→</span>
                            <span className="text-[#8B90A0]">Luồng truyền</span>
                            <span className="font-mono font-medium text-[#A5B8FF] tabular-nums">
                              {streamW} × {streamH}
                            </span>
                          </div>
                          <p className="mt-1 text-[11px] text-[#7E8496]">
                            {renderScale === "100"
                              ? "Truyền nguyên độ phân giải gốc, ưu tiên độ nét tối đa trên màn hình lớn."
                              : renderScale === "auto"
                              ? `Tự động thu nhỏ khi mạng yếu hoặc màn khách mật độ điểm ảnh cao (giảm ~${pixelReductionPct}% băng thông).`
                              : `Giảm ~${pixelReductionPct}% điểm ảnh mã hóa & băng thông, vẫn sắc nét trên điện thoại.`}
                          </p>
                        </div>
                      </div>
                    </div>
                  </div>

                  <div className="flex items-center justify-between gap-4">
                    <div className="max-w-md">
                      <div className="text-sm text-[#ECEEF2]">
                        Tắt màn hình vật lý riêng tư
                      </div>
                      <p className="mt-0.5 text-xs text-[#7E8496]">
                        Tự động tắt màn hình thật khi đang truyền phát và bật lại ngay khi ngắt phiên.
                      </p>
                    </div>
                    <Switch
                      checked={ss.privacy_blank_monitors ?? false}
                      onChange={(privacy_blank_monitors) =>
                        updateStream({ privacy_blank_monitors })
                      }
                      ariaLabel="Tắt màn hình vật lý riêng tư"
                    />
                  </div>

                  <div className="flex items-center justify-between gap-4">
                    <div className="max-w-md">
                      <div className="text-sm text-[#ECEEF2]">
                        Tự động ép chế độ Tablet (cảm ứng)
                      </div>
                      <p className="mt-0.5 text-xs text-[#7E8496]">
                        Tạm bật bàn phím ảo tự động &amp; chế độ Tablet (HKCU + ConvertibleSlateMode) khi đang truyền phát, tự khôi phục về mặc định khi ngắt phiên.
                      </p>
                    </div>
                    <Switch
                      checked={ss.auto_tablet_mode ?? false}
                      onChange={(auto_tablet_mode) =>
                        updateStream({ auto_tablet_mode })
                      }
                      ariaLabel="Tự động ép chế độ Tablet"
                    />
                  </div>
                </div>
              ) : (
                <div className="pt-4 border-t border-white/[0.05] space-y-3">
                  <div className="text-xs font-medium text-[#9BA3B8]">
                    Chọn màn hình vật lý phát hình
                  </div>
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    {displays.map((disp) => {
                      const selected = (ss.output_index ?? 0) === disp.index;
                      return (
                        <button
                          key={disp.index}
                          type="button"
                          onClick={() => updateStream({ output_index: disp.index })}
                          className={`cursor-pointer text-left rounded-xl p-4 border transition-colors ${
                            selected
                              ? "bg-[#1A1E29] border-[#6B8AFF]/45"
                              : "bg-[#101218] border-white/[0.06] hover:border-white/[0.12]"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-sm font-medium text-[#F4F6FA] truncate">
                              {disp.name}
                            </span>
                            {selected && (
                              <Check className="h-4 w-4 text-[#6B8AFF] shrink-0" />
                            )}
                          </div>
                          <div className="mt-1 text-xs text-[#8B90A0] font-mono tabular-nums">
                            {disp.width} × {disp.height}
                            {disp.is_primary ? " · Màn hình chính" : ""}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            <div className="p-6 flex items-center justify-between gap-4">
              <div className="max-w-md">
                <div className="text-sm font-medium text-[#F4F6FA]">
                  Truyền âm thanh Windows
                </div>
                <p className="mt-1 text-xs text-[#8B90A0]">
                  Phát âm thanh hệ thống sang thiết bị khách kèm hỗ trợ nhận micro 2 chiều.
                </p>
              </div>
              <Switch
                checked={ss.audio_enabled ?? true}
                onChange={(audio_enabled) => updateStream({ audio_enabled })}
                ariaLabel="Bật truyền âm thanh Host"
              />
            </div>
          </motion.div>
        )}

        {/* Tab 2: Stream Quality + Network Probe */}
        {activeTab === "stream" && (
          <motion.div
            key="tab-stream"
            variants={viewTransitionVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="rounded-2xl bg-[#13151B] border border-white/[0.06] divide-y divide-white/[0.06]"
          >
            <div className="p-6 flex flex-wrap items-center justify-between gap-4">
              <div>
                <div className="text-sm font-medium text-[#F4F6FA]">
                  Tốc độ khung hình
                </div>
                <p className="mt-1 text-xs text-[#8B90A0]">
                  Khuyến nghị 60 FPS cho văn phòng và 120 FPS cho chuyển động mượt mà.
                </p>
              </div>
              <SegmentedControl<FpsOption>
                ariaLabel="Chọn tốc độ khung hình"
                value={ss.fps}
                onChange={(fps) => updateStream({ fps })}
                options={[
                  { value: 60, label: "60 FPS" },
                  { value: 90, label: "90 FPS" },
                  { value: 120, label: "120 FPS" },
                ]}
              />
            </div>

            <div className="p-6 flex flex-wrap items-center justify-between gap-4">
              <div>
                <div className="text-sm font-medium text-[#F4F6FA]">
                  Bộ mã hóa phần cứng
                </div>
                <p className="mt-1 text-xs text-[#8B90A0]">
                  Chế độ Tự động sẽ tự thương lượng AV1 / HEVC / H.264 theo phần cứng hai máy.
                </p>
              </div>
              <SegmentedControl<CodecOption>
                ariaLabel="Chọn bộ mã hóa video"
                value={ss.codec}
                onChange={(codec) => updateStream({ codec })}
                options={[
                  { value: "auto", label: "Tự động" },
                  { value: "av1", label: "AV1" },
                  { value: "hevc", label: "HEVC" },
                  { value: "h264", label: "H.264" },
                ]}
              />
            </div>

            <div className="p-6 space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Chất lượng hình ảnh
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed">
                    {qualityPreset === "auto"
                      ? "Tự cân chỉnh băng thông theo độ ổn định đường truyền, hạn chế giật lag."
                      : qualityPreset === "low"
                      ? "Tiết kiệm băng thông (~8 Mbps), ưu tiên độ mượt khi mạng yếu."
                      : qualityPreset === "balanced"
                      ? "Cân bằng giữa độ nét và độ trễ (~20 Mbps), phù hợp hằng ngày."
                      : qualityPreset === "high"
                      ? "Sắc nét (~40 Mbps), giữ chi tiết tốt trên Wi-Fi 5/6 ổn định."
                      : qualityPreset === "ultra"
                      ? "Chất lượng tối đa (~75 Mbps), gần như nguyên bản trên LAN tốc độ cao."
                      : "Chế độ Nâng cao — tự thiết lập giới hạn băng thông tối đa thủ công."}
                  </p>
                </div>
                <SegmentedControl<QualityPreset>
                  ariaLabel="Chọn mức chất lượng hình ảnh"
                  value={qualityPreset}
                  onChange={handleQualityPresetChange}
                  options={[
                    { value: "auto", label: "Tự động" },
                    { value: "low", label: "Tiết kiệm" },
                    { value: "balanced", label: "Cân bằng" },
                    { value: "high", label: "Sắc nét" },
                    { value: "ultra", label: "Tối đa" },
                    { value: "custom", label: "Nâng cao" },
                  ]}
                />
              </div>

              <AnimatePresence initial={false}>
                {qualityPreset === "custom" && (
                  <motion.div
                    initial={{ opacity: 0, height: 0 }}
                    animate={{ opacity: 1, height: "auto" }}
                    exit={{ opacity: 0, height: 0 }}
                    transition={{ duration: 0.18, ease: EASE_SMOOTH }}
                    className="overflow-hidden"
                  >
                    <div className="rounded-xl bg-[#0F1117] border border-white/[0.06] px-4 py-3.5 space-y-2.5">
                      <div className="flex items-center justify-between text-xs">
                        <span className="text-[#9BA3B8]">
                          Băng thông tối đa thủ công
                        </span>
                        <span className="font-mono font-semibold text-[#A5B8FF] tabular-nums">
                          {customBitrateMbps} Mbps
                        </span>
                      </div>
                      <input
                        type="range"
                        min={5}
                        max={120}
                        step={5}
                        value={customBitrateMbps}
                        onChange={(e) =>
                          updateStream({
                            quality_preset: "custom",
                            max_bitrate_kbps: Number(e.target.value) * 1000,
                          })
                        }
                        aria-label="Tùy chỉnh băng thông tối đa theo Mbps"
                        className="w-full accent-[#6B8AFF] cursor-pointer"
                      />
                      <div className="flex items-center justify-between font-mono text-[10.5px] text-[#6E7485] tabular-nums">
                        <span>5 Mbps</span>
                        <span>30 Mbps</span>
                        <span>60 Mbps</span>
                        <span>90 Mbps</span>
                        <span>120 Mbps</span>
                      </div>
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>

              {/* Network Quality Measurement & Bitrate Advisor */}
              <div className="rounded-xl bg-[#0F1117] border border-white/[0.06] px-4 py-4 space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="flex items-center gap-2.5 min-w-0">
                    <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#1A1E2A] text-[#8CA6FF]">
                      <Activity className="h-4 w-4" />
                    </div>
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-[#F4F6FA]">
                        Đo tình trạng đường truyền & Gợi ý mức Mbps
                      </div>
                      <div className="text-[11px] text-[#7E8496]">
                        Kiểm tra độ trễ, dao động và mất gói để đề xuất cấu hình tối ưu
                      </div>
                    </div>
                  </div>

                  <button
                    type="button"
                    onClick={onProbeNetwork}
                    disabled={probingNetwork}
                    className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#1C202C] hover:bg-[#252A3A] disabled:opacity-60 border border-white/[0.08] px-3.5 py-2 text-xs font-medium text-[#ECEEF2] transition-colors whitespace-nowrap shrink-0"
                  >
                    {probingNetwork ? (
                      <>
                        <Loader2 className="h-3.5 w-3.5 animate-spin text-[#8CA6FF]" />
                        Đang đo…
                      </>
                    ) : (
                      <>
                        <Sparkles className="h-3.5 w-3.5 text-[#8CA6FF]" />
                        Đo đường truyền
                      </>
                    )}
                  </button>
                </div>

                <AnimatePresence initial={false}>
                  {probeResult && (
                    <motion.div
                      initial={{ opacity: 0, height: 0 }}
                      animate={{ opacity: 1, height: "auto" }}
                      exit={{ opacity: 0, height: 0 }}
                      transition={{ duration: 0.2, ease: EASE_SMOOTH }}
                      className="overflow-hidden"
                    >
                      <div className="pt-3 border-t border-white/[0.06] flex flex-wrap items-center justify-between gap-3">
                        <div className="space-y-1 min-w-0">
                          <div className="flex flex-wrap items-center gap-2 text-xs font-mono tabular-nums">
                            <span className="font-sans font-semibold text-[#6EE7B7]">
                              {probeResult.grade}
                            </span>
                            <span className="text-[#5C6274]">·</span>
                            <span className="text-[#ECEEF2]">
                              {probeResult.rtt_ms} ms
                            </span>
                            <span className="text-[#5C6274]">·</span>
                            <span className="text-[#9BA3B8]">
                              Dao động {probeResult.jitter_ms} ms
                            </span>
                            <span className="text-[#5C6274]">·</span>
                            <span className="text-[#9BA3B8]">
                              Mất gói {probeResult.loss_pct.toFixed(1)}%
                            </span>
                            <span className="text-[#5C6274]">·</span>
                            <span className="text-[#A5B8FF] font-semibold">
                              Gợi ý {probeResult.recommended_bitrate_mbps} Mbps
                            </span>
                          </div>
                          <p className="text-[11.5px] text-[#8B90A0] leading-relaxed">
                            {probeResult.summary}
                          </p>
                        </div>

                        <button
                          type="button"
                          onClick={handleApplyRecommendation}
                          className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-3.5 py-2 text-xs font-semibold text-[#0B0C0F] transition-colors whitespace-nowrap shrink-0"
                        >
                          <Check className="h-3.5 w-3.5" />
                          Áp dụng gợi ý
                        </button>
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </div>

            <div className="p-6 flex items-center justify-between gap-4">
              <div className="max-w-md">
                <div className="text-sm font-medium text-[#F4F6FA]">
                  Hiển thị thông số luồng
                </div>
                <p className="mt-1 text-xs text-[#8B90A0]">
                  Hiển thị gọn FPS, Mbps và độ trễ ở góc trên cửa sổ khi kết nối.
                </p>
              </div>
              <Switch
                checked={ss.show_hud}
                onChange={(show_hud) => updateStream({ show_hud })}
                ariaLabel="Bật hiển thị thông số luồng"
              />
            </div>
          </motion.div>
        )}

        {/* Tab 3: Security & Trusted Devices */}
        {activeTab === "security" && (
          <motion.div
            key="tab-security"
            variants={viewTransitionVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="space-y-6"
          >
            <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] divide-y divide-white/[0.06]">
              <div className="p-6 space-y-4">
                <div className="flex items-center justify-between gap-4">
                  <div className="max-w-md">
                    <div className="text-sm font-medium text-[#F4F6FA]">
                      Bảo vệ kết nối LAN trực tiếp bằng PIN 6 số
                    </div>
                    <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed">
                      Yêu cầu nhập mã PIN 6 số khi kết nối nội bộ. Tự khóa IP 60 giây nếu nhập sai 3 lần.
                    </p>
                  </div>
                  <Switch
                    checked={state.direct_lan_enabled}
                    onChange={(direct_lan_enabled) =>
                      onUpdateSettings({ direct_lan_enabled }, "Đã cập nhật bảo vệ PIN LAN")
                    }
                    ariaLabel="Bật bảo vệ PIN LAN"
                  />
                </div>

                {state.direct_lan_enabled && state.host_lan_pin && (
                  <div className="flex items-center justify-between gap-3 rounded-xl bg-white/[0.03] border border-white/[0.06] px-4 py-3">
                    <div>
                      <div className="text-xs text-[#8B90A0]">Mã PIN LAN hiện tại</div>
                      <div className="mt-0.5 font-mono text-base font-semibold text-[#A5B8FF] tracking-widest tabular-nums">
                        {state.host_lan_pin.slice(0, 3)} {state.host_lan_pin.slice(3)}
                      </div>
                    </div>
                    <div className="flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => {
                          if (!state.host_lan_pin) return;
                          navigator.clipboard?.writeText(state.host_lan_pin).catch(() => {});
                          setCopiedPin(true);
                          window.setTimeout(() => setCopiedPin(false), 1600);
                        }}
                        className="cursor-pointer inline-flex items-center gap-1.5 rounded-lg bg-white/[0.05] px-3 py-1.5 text-xs text-[#ECEEF2] hover:bg-white/[0.09] transition-colors"
                      >
                        {copiedPin ? (
                          <Check className="h-3.5 w-3.5 text-[#34D399]" />
                        ) : (
                          <Copy className="h-3.5 w-3.5" />
                        )}
                        {copiedPin ? "Đã chép" : "Sao chép"}
                      </button>
                      <button
                        type="button"
                        onClick={onRegeneratePin}
                        className="cursor-pointer inline-flex items-center gap-1.5 rounded-lg bg-white/[0.05] px-3 py-1.5 text-xs text-[#ECEEF2] hover:bg-white/[0.09] transition-colors"
                      >
                        <RefreshCw className="h-3.5 w-3.5" />
                        Đổi mã PIN
                      </button>
                    </div>
                  </div>
                )}
              </div>

              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Từ chối kết nối mới khi đang bận
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    Chống chiếm phiên khi đã có thiết bị đang điều khiển máy Host này.
                  </p>
                </div>
                <Switch
                  checked={state.reject_when_busy}
                  onChange={(reject_when_busy) =>
                    onUpdateSettings({ reject_when_busy }, "Đã cập nhật chống chiếm phiên")
                  }
                  ariaLabel="Từ chối kết nối mới khi đang bận"
                />
              </div>
            </div>

            {/* Trusted Devices */}
            <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden">
              <div className="px-6 py-4 border-b border-white/[0.06]">
                <h2 className="text-sm font-medium text-[#F4F6FA]">
                  Thiết bị tin cậy đã ghi nhớ ({state.trusted_devices.length})
                </h2>
                <p className="mt-0.5 text-xs text-[#8B90A0]">
                  Thiết bị cùng tài khoản Google luôn tự tin cậy. Dưới đây là các thiết bị khách đã được ghi nhớ khóa Noise_XX.
                </p>
              </div>

              {state.trusted_devices.length === 0 ? (
                <div className="px-6 py-8 text-center text-xs text-[#7E8496]">
                  Chưa có thiết bị khách nào được ghi nhớ. Khi duyệt kết nối lạ, bạn có thể chọn &ldquo;Ghi nhớ thiết bị&rdquo;.
                </div>
              ) : (
                <div className="divide-y divide-white/[0.06]">
                  <AnimatePresence initial={false}>
                    {state.trusted_devices.map((devId) => (
                      <motion.div
                        key={devId}
                        layout
                        initial={{ opacity: 0, y: 6 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, height: 0 }}
                        transition={{ duration: 0.18, ease: EASE_SMOOTH }}
                        className="px-6 py-4 flex items-center justify-between gap-4 overflow-hidden"
                      >
                        <div className="flex items-center gap-3.5 min-w-0">
                          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-[#1B1E26] text-[#AEB4C4]">
                            <Monitor className="h-4 w-4" />
                          </div>
                          <div className="min-w-0">
                            <div className="text-sm font-medium text-[#F4F6FA] truncate font-mono">
                              {devId}
                            </div>
                            <div className="mt-0.5 text-xs text-[#8B90A0]">
                              Đã ghi nhớ khóa Noise_XX
                            </div>
                          </div>
                        </div>

                        <button
                          type="button"
                          onClick={() => onRemoveTrustedDevice(devId)}
                          className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs text-[#FCA5A5] hover:bg-[#F87171]/12 transition-colors whitespace-nowrap shrink-0"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          Gỡ tin cậy
                        </button>
                      </motion.div>
                    ))}
                  </AnimatePresence>
                </div>
              )}
            </div>
          </motion.div>
        )}

        {/* Tab 4: System & Network */}
        {activeTab === "system" && (
          <motion.div
            key="tab-system"
            variants={viewTransitionVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="space-y-6"
          >
            <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] divide-y divide-white/[0.06]">
              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Khởi động cùng Windows
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    Tự động mở Aether khi đăng nhập Windows.
                  </p>
                </div>
                <Switch
                  checked={state.auto_start}
                  onChange={(auto_start) =>
                    onUpdateSettings({ auto_start }, "Đã cập nhật khởi động cùng Windows")
                  }
                  ariaLabel="Khởi động cùng Windows"
                />
              </div>

              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Khởi động cùng Windows với quyền Admin
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    Chạy Host ở quyền Administrator qua Task Scheduler để điều khiển được các game/launcher yêu cầu quyền Admin.
                  </p>
                </div>
                <Switch
                  checked={state.auto_start_admin}
                  onChange={(auto_start_admin) =>
                    onUpdateSettings(
                      {
                        auto_start_admin,
                        auto_start: auto_start_admin ? true : state.auto_start,
                      },
                      auto_start_admin
                        ? "Đã bật tự khởi động với quyền Admin"
                        : "Đã tắt tự khởi động quyền Admin"
                    )
                  }
                  ariaLabel="Khởi động cùng Windows với quyền Admin"
                />
              </div>

              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
                    <span>Chạy nền cấp hệ thống (Service SYSTEM)</span>
                    {state.service_running ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 border border-emerald-500/25">
                        <Shield className="w-3 h-3" />
                        Đang chạy (SYSTEM)
                      </span>
                    ) : state.service_installed ? (
                      <span className="inline-flex items-center rounded-full bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300 border border-amber-500/20">
                        Đã cài (chưa chạy)
                      </span>
                    ) : (
                      <span className="inline-flex items-center rounded-full bg-white/5 px-2.5 py-0.5 text-[11px] font-medium text-[#8B90A0] border border-white/10">
                        Chưa cài đặt
                      </span>
                    )}
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    Chạy Host dưới quyền LocalSystem ngay khi bật máy (kể cả khi chưa mở khóa Windows) để capture và điều khiển được hộp thoại UAC, màn hình khóa và mọi app Admin.
                  </p>
                  {serviceError && (
                    <p className="mt-2 text-xs text-rose-400">{serviceError}</p>
                  )}
                </div>
                <div className="shrink-0 flex items-center gap-2">
                  {state.service_running ? (
                    <button
                      type="button"
                      disabled={serviceBusy}
                      onClick={() => handleServiceAction("restart_system_service")}
                      className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-white/5 hover:bg-white/10 disabled:opacity-50 border border-white/15 px-3.5 py-2 text-xs font-medium text-[#F4F6FA] transition-colors cursor-pointer"
                    >
                      {serviceBusy ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <RefreshCw className="w-3.5 h-3.5" />
                      )}
                      <span>Khởi động lại</span>
                    </button>
                  ) : (
                    <button
                      type="button"
                      disabled={serviceBusy}
                      onClick={() => handleServiceAction("install_system_service")}
                      className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-emerald-500/15 hover:bg-emerald-500/25 disabled:opacity-50 border border-emerald-400/30 px-4 py-2 text-xs font-medium text-emerald-200 transition-colors cursor-pointer"
                    >
                      {serviceBusy ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Shield className="w-3.5 h-3.5" />
                      )}
                      <span>
                        {state.service_installed ? "Bật lại Service" : "Cài đặt & Bật Service SYSTEM"}
                      </span>
                    </button>
                  )}
                  {state.service_installed && (
                    <button
                      type="button"
                      disabled={serviceBusy}
                      onClick={() => handleServiceAction("uninstall_system_service")}
                      className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-rose-500/10 hover:bg-rose-500/20 disabled:opacity-50 border border-rose-400/25 px-4 py-2 text-xs font-medium text-rose-200 transition-colors cursor-pointer"
                    >
                      {serviceBusy ? (
                        <Loader2 className="w-3.5 h-3.5 animate-spin" />
                      ) : (
                        <Shield className="w-3.5 h-3.5" />
                      )}
                      <span>Gỡ Service hệ thống</span>
                    </button>
                  )}
                </div>
              </div>

              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
                    <span>Quyền phiên hiện tại</span>
                    {state.is_admin ? (
                      <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 border border-emerald-500/25">
                        <Shield className="w-3 h-3" />
                        Đang chạy quyền Admin
                      </span>
                    ) : (
                      <span className="inline-flex items-center rounded-full bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300 border border-amber-500/20">
                        Quyền thường (User)
                      </span>
                    )}
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    {state.is_admin
                      ? "Phiên Host hiện tại đã có quyền Administrator, có thể điều khiển các launcher/game nâng quyền."
                      : "Khởi động lại ứng dụng với hộp thoại UAC để cấp quyền Administrator ngay lập tức cho phiên này."}
                  </p>
                  {relaunchError && (
                    <p className="mt-2 text-xs text-rose-400">{relaunchError}</p>
                  )}
                </div>
                {!state.is_admin && (
                  <button
                    type="button"
                    disabled={relaunchingAdmin}
                    onClick={handleRelaunchAsAdmin}
                    className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-indigo-500/15 hover:bg-indigo-500/25 disabled:opacity-50 border border-indigo-400/30 px-4 py-2 text-xs font-medium text-indigo-200 transition-colors cursor-pointer"
                  >
                    {relaunchingAdmin ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Shield className="w-3.5 h-3.5" />
                    )}
                    <span>Khởi động lại với quyền Admin</span>
                  </button>
                )}
              </div>

              <div className="p-6 flex items-center justify-between gap-4">
                <div className="max-w-md">
                  <div className="text-sm font-medium text-[#F4F6FA]">
                    Thu gọn xuống khay hệ thống khi bấm đóng
                  </div>
                  <p className="mt-1 text-xs text-[#8B90A0]">
                    Giữ dịch vụ Host chạy nền để luôn sẵn sàng nhận kết nối từ xa.
                  </p>
                </div>
                <Switch
                  checked={state.minimize_to_tray}
                  onChange={(minimize_to_tray) =>
                    onUpdateSettings({ minimize_to_tray }, "Đã lưu tùy chọn thu gọn")
                  }
                  ariaLabel="Thu gọn xuống khay hệ thống khi đóng cửa sổ"
                />
              </div>
            </div>

            <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] p-6 space-y-4">
              <div className="text-sm font-medium text-[#F4F6FA]">
                Định danh & Cấu hình mạng nâng cao
              </div>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div>
                  <label htmlFor="machine-name-input" className="block text-xs text-[#8B90A0] mb-1.5">
                    Tên hiển thị máy
                  </label>
                  <input
                    id="machine-name-input"
                    type="text"
                    defaultValue={state.device_name}
                    onBlur={(e) => {
                      const val = e.target.value.trim();
                      if (val && val !== state.device_name) {
                        onUpdateSettings({ device_name: val }, "Đã cập nhật tên máy");
                      }
                    }}
                    className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 text-sm text-[#F4F6FA] focus:outline-none transition-colors"
                  />
                </div>

                <div>
                  <label htmlFor="device-id-input" className="block text-xs text-[#8B90A0] mb-1.5">
                    Mã máy chủ
                  </label>
                  <div className="flex items-center gap-2">
                    <input
                      id="device-id-input"
                      type="text"
                      readOnly
                      value={state.device_id}
                      className="w-full rounded-xl bg-[#0D0F14] border border-white/[0.06] px-3.5 py-2.5 font-mono text-xs text-[#9BA3B8] focus:outline-none"
                    />
                    <button
                      type="button"
                      onClick={handleCopyDeviceId}
                      className="cursor-pointer rounded-xl bg-[#1B1E26] hover:bg-[#232734] border border-white/[0.07] p-2.5 text-[#C8CDD9] transition-colors shrink-0"
                      aria-label="Sao chép mã máy chủ"
                    >
                      {copiedId ? (
                        <Check className="h-4 w-4 text-[#34D399]" />
                      ) : (
                        <Copy className="h-4 w-4" />
                      )}
                    </button>
                  </div>
                </div>

                <div>
                  <label htmlFor="signaling-url-input" className="block text-xs text-[#8B90A0] mb-1.5">
                    Signaling URL
                  </label>
                  <input
                    id="signaling-url-input"
                    type="text"
                    defaultValue={state.signal_url}
                    onBlur={(e) => {
                      const val = e.target.value.trim();
                      if (val && val !== state.signal_url) {
                        onUpdateSettings({ signal_url: val }, "Đã lưu Signaling URL");
                      }
                    }}
                    className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs text-[#F4F6FA] focus:outline-none transition-colors"
                  />
                </div>

                <div>
                  <label htmlFor="stun-server-input" className="block text-xs text-[#8B90A0] mb-1.5">
                    STUN Server
                  </label>
                  <input
                    id="stun-server-input"
                    type="text"
                    defaultValue={state.stun_url}
                    onBlur={(e) => {
                      const val = e.target.value.trim();
                      if (val && val !== state.stun_url) {
                        onUpdateSettings({ stun_url: val }, "Đã lưu STUN Server");
                      }
                    }}
                    className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs text-[#F4F6FA] focus:outline-none transition-colors"
                  />
                </div>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
