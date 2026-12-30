import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import {
  Check,
  ChevronDown,
  Copy,
  EyeOff,
  PhoneOff,
  Power,
  Terminal,
  Volume2,
  VolumeX,
} from "lucide-react";
import type { DisplayInfo, UiStateSnapshot } from "../types/aether";
import { EASE_SMOOTH } from "../lib/motion";

interface HostStatusBannerProps {
  state: UiStateSnapshot;
  displays: DisplayInfo[];
  onToggleHost: () => void;
  onDisconnectSession: (sessionId: number) => void;
  onTogglePrivacyBlank: () => void;
  onToggleHostAudio: () => void;
}

export const HostStatusBanner: React.FC<HostStatusBannerProps> = ({
  state,
  displays,
  onToggleHost,
  onDisconnectSession,
  onTogglePrivacyBlank,
  onToggleHostAudio,
}) => {
  const [logsExpanded, setLogsExpanded] = useState(false);
  const [copiedLogs, setCopiedLogs] = useState(false);

  const isClientOnly = state.device_mode === "client";
  const ss = state.stream_settings;
  const currentDisplay = displays.find((d) => d.index === (ss.output_index ?? 0));
  const scale = ss.render_scale ?? "auto";
  const scaleSuffix =
    scale === "100" ? "" : scale === "auto" ? " · Luồng tự động" : ` · Luồng ${scale}%`;

  const captureSummary = ss.use_vdd
    ? `Màn hình ảo VDD · ${ss.resolution === "native" ? "Gốc" : ss.resolution}${scaleSuffix} · ${ss.fps} FPS`
    : `${currentDisplay?.name ?? "Màn hình vật lý"} · ${ss.fps} FPS`;

  const modeLabel =
    state.device_mode === "both"
      ? "Host & Client"
      : state.device_mode === "host"
      ? "Chỉ Host"
      : "Chỉ Client";

  const handleCopyLogs = () => {
    navigator.clipboard?.writeText(state.logs.join("\n")).catch(() => {});
    setCopiedLogs(true);
    window.setTimeout(() => setCopiedLogs(false), 1600);
  };

  if (isClientOnly) {
    return (
      <section className="rounded-2xl bg-[#13151B] border border-white/[0.06] px-6 py-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="min-w-0">
            <div className="flex items-center gap-2.5">
              <span className="h-2 w-2 rounded-full bg-[#5C6274]" aria-hidden="true" />
              <h2 className="text-[15px] font-semibold text-[#ECEEF2] truncate">
                {state.device_name}
              </h2>
            </div>
            <p className="mt-1 text-xs text-[#8B90A0]">
              Đang ở chế độ Chỉ Client · Dịch vụ Host đang tắt · Bạn có thể kết nối tới các máy khác ở mục Kết nối
            </p>
          </div>
          <span className="text-xs text-[#6E7485] whitespace-nowrap shrink-0">
            Mã hóa Noise_XX
          </span>
        </div>
      </section>
    );
  }

  const activeSession = state.active_session;
  const stats = state.session_stats;
  const audioEnabled = ss.audio_enabled ?? true;
  const privacyBlank = ss.privacy_blank_monitors ?? false;

  return (
    <section className="rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden">
      {/* Primary Host Header Row */}
      <div className="px-6 py-5 flex flex-wrap items-center justify-between gap-4">
        <div className="min-w-0">
          <div className="flex items-center gap-2.5">
            <span
              className={`h-2 w-2 rounded-full shrink-0 transition-colors duration-200 ${
                activeSession
                  ? "bg-[#6B8AFF]"
                  : state.host_running
                  ? "bg-[#34D399]"
                  : "bg-[#5C6274]"
              }`}
              aria-hidden="true"
            />
            <h2 className="text-[15px] font-semibold text-[#F4F6FA] truncate">
              {state.device_name}
            </h2>
            <span className="text-xs text-[#8B90A0] whitespace-nowrap shrink-0">
              {activeSession
                ? "Đang truyền phát"
                : state.host_running
                ? "Sẵn sàng"
                : "Đang tắt"}
            </span>
          </div>

          <div className="mt-1.5 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-[#8B90A0]">
            <span>{modeLabel}</span>
            <span aria-hidden="true">·</span>
            <span>{captureSummary}</span>
            <span aria-hidden="true">·</span>
            <span>{ss.codec === "auto" ? "Codec tự động" : ss.codec.toUpperCase()}</span>
          </div>
        </div>

        {/* Right Controls */}
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={() => setLogsExpanded((prev) => !prev)}
            className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs text-[#9BA3B8] hover:bg-white/[0.05] hover:text-[#ECEEF2] transition-colors whitespace-nowrap shrink-0"
            aria-expanded={logsExpanded}
          >
            <Terminal className="h-3.5 w-3.5" />
            Nhật ký
            <motion.span
              animate={{ rotate: logsExpanded ? 180 : 0 }}
              transition={{ duration: 0.18, ease: EASE_SMOOTH }}
              className="inline-flex"
            >
              <ChevronDown className="h-3.5 w-3.5" />
            </motion.span>
          </button>

          {activeSession ? (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              onClick={() => onDisconnectSession(activeSession.session_id)}
              className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#F87171]/12 hover:bg-[#F87171]/20 border border-[#F87171]/25 px-4 py-2 text-xs font-medium text-[#FCA5A5] transition-colors whitespace-nowrap shrink-0"
            >
              <PhoneOff className="h-3.5 w-3.5" />
              Ngắt phiên
            </motion.button>
          ) : (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              onClick={onToggleHost}
              className={`cursor-pointer inline-flex items-center gap-2 rounded-xl px-4 py-2 text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                state.host_running
                  ? "bg-[#1B1E26] hover:bg-[#232733] text-[#D8DCE6] border border-white/[0.08]"
                  : "bg-[#6B8AFF] hover:bg-[#7A96FF] text-[#0B0C0F]"
              }`}
            >
              <Power className="h-3.5 w-3.5" />
              {state.host_running ? "Tạm tắt Host" : "Bật Host"}
            </motion.button>
          )}
        </div>
      </div>

      {/* Live Streaming Telemetry Strip */}
      <AnimatePresence initial={false}>
        {activeSession && (
          <motion.div
            key="live-session-strip"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.22, ease: EASE_SMOOTH }}
            className="overflow-hidden"
          >
            <div className="border-t border-white/[0.06] bg-[#161922]/70 px-6 py-4 flex flex-wrap items-center justify-between gap-4">
              <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
                <div>
                  <div className="text-[11px] text-[#7A8091]">Thiết bị đang kết nối</div>
                  <div className="mt-0.5 text-sm font-medium text-[#F4F6FA]">
                    {activeSession.peer}
                    <span className="ml-2 text-xs font-normal text-[#8B90A0]">
                      {activeSession.route}
                    </span>
                  </div>
                </div>

                <div className="h-7 w-px bg-white/[0.07] hidden sm:block" aria-hidden="true" />

                <div>
                  <div className="text-[11px] text-[#7A8091]">Thông số luồng trực tiếp</div>
                  <div className="mt-0.5 font-mono text-xs font-medium text-[#ECEEF2] tabular-nums flex items-center gap-2">
                    <span>{stats ? `${Math.round(stats.fps)} FPS` : `${ss.fps} FPS`}</span>
                    <span className="text-[#5C6274]">·</span>
                    <span>
                      {stats ? `${(stats.bitrate_kbps / 1000).toFixed(1)} Mbps` : "Đang đo…"}
                    </span>
                    <span className="text-[#5C6274]">·</span>
                    <span>{stats ? `${stats.rtt_ms} ms RTT` : "—"}</span>
                    <span className="text-[#5C6274]">·</span>
                    <span className="text-[#9BA3B8]">{activeSession.codec}</span>
                  </div>
                </div>
              </div>

              <div className="flex items-center gap-2 shrink-0">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  onClick={onTogglePrivacyBlank}
                  className={`cursor-pointer inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                    privacyBlank
                      ? "bg-[#6B8AFF]/15 text-[#A5B8FF] border border-[#6B8AFF]/25"
                      : "bg-[#1C1F27] text-[#9BA3B8] hover:text-[#ECEEF2] border border-white/[0.06]"
                  }`}
                >
                  <EyeOff className="h-3.5 w-3.5" />
                  {privacyBlank ? "Đang ẩn màn hình" : "Ẩn màn hình"}
                </motion.button>

                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  onClick={onToggleHostAudio}
                  className={`cursor-pointer inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                    audioEnabled
                      ? "bg-[#1C1F27] text-[#D8DCE6] hover:bg-[#242834] border border-white/[0.06]"
                      : "bg-[#1C1F27] text-[#7A8091] hover:text-[#D8DCE6] border border-white/[0.06]"
                  }`}
                >
                  {audioEnabled ? (
                    <Volume2 className="h-3.5 w-3.5" />
                  ) : (
                    <VolumeX className="h-3.5 w-3.5" />
                  )}
                  {audioEnabled ? "Âm thanh bật" : "Đã tắt tiếng"}
                </motion.button>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Collapsible Host Logs Drawer */}
      <AnimatePresence initial={false}>
        {logsExpanded && (
          <motion.div
            key="host-logs-drawer"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.22, ease: EASE_SMOOTH }}
            className="overflow-hidden"
          >
            <div className="border-t border-white/[0.06] bg-[#0E1015] px-6 py-4 space-y-2.5">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-medium text-[#7E8496]">
                  Nhật ký hoạt động ({state.logs.length})
                </span>
                <button
                  type="button"
                  onClick={handleCopyLogs}
                  className="cursor-pointer inline-flex items-center gap-1.5 rounded-lg px-2.5 py-1 text-[11px] text-[#AEB4C4] hover:bg-white/[0.06] transition-colors"
                >
                  {copiedLogs ? (
                    <>
                      <Check className="h-3 w-3 text-[#34D399]" />
                      Đã sao chép
                    </>
                  ) : (
                    <>
                      <Copy className="h-3 w-3" />
                      Sao chép nhật ký
                    </>
                  )}
                </button>
              </div>
              <div className="max-h-44 overflow-y-auto space-y-1 font-mono text-[11.5px] leading-relaxed">
                {state.logs.length === 0 ? (
                  <div className="text-[#6E7485]">Chưa có nhật ký nào.</div>
                ) : (
                  [...state.logs].reverse().map((line, i) => (
                    <div key={i} className="text-[#AEB4C4] break-all">
                      {line}
                    </div>
                  ))
                )}
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </section>
  );
};
