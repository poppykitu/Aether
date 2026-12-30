import React from "react";
import { AnimatePresence, motion } from "motion/react";
import { Activity, Check, Loader2, Sparkles } from "lucide-react";
import {
  inferQualityPreset,
  type CodecOption,
  type FpsOption,
  type NetworkProbeResult,
  type QualityPreset,
  type StreamSettings,
} from "../../types/aether";
import { SegmentedControl, Switch } from "../UiPrimitives";
import { EASE_SMOOTH, viewTransitionVariants } from "../../lib/motion";

interface SettingsStreamTabProps {
  ss: StreamSettings;
  probeResult: NetworkProbeResult | null;
  probingNetwork: boolean;
  onProbeNetwork: () => void;
  onUpdateStream: (patch: Partial<StreamSettings>, toastLabel?: string) => void;
  onQualityPresetChange: (preset: QualityPreset) => void;
  onApplyRecommendation: () => void;
}

export const SettingsStreamTab: React.FC<SettingsStreamTabProps> = ({
  ss,
  probeResult,
  probingNetwork,
  onProbeNetwork,
  onUpdateStream,
  onQualityPresetChange,
  onApplyRecommendation,
}) => {
  const qualityPreset = inferQualityPreset(ss);
  const customBitrateMbps = Math.max(
    5,
    Math.min(120, Math.round((ss.max_bitrate_kbps ?? 35_000) / 1000)),
  );

  return (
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
          <div className="text-sm font-medium text-[#F4F6FA]">Tốc độ khung hình</div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Khuyến nghị 60 FPS cho văn phòng và 120 FPS cho chuyển động mượt mà.
          </p>
        </div>
        <SegmentedControl<FpsOption>
          ariaLabel="Chọn tốc độ khung hình"
          value={ss.fps}
          onChange={(fps) => onUpdateStream({ fps })}
          options={[
            { value: 60, label: "60 FPS" },
            { value: 90, label: "90 FPS" },
            { value: 120, label: "120 FPS" },
          ]}
        />
      </div>

      <div className="p-6 flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="text-sm font-medium text-[#F4F6FA]">Bộ mã hóa phần cứng</div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Chế độ Tự động sẽ tự thương lượng AV1 / HEVC / H.264 theo phần cứng hai máy.
          </p>
        </div>
        <SegmentedControl<CodecOption>
          ariaLabel="Chọn bộ mã hóa video"
          value={ss.codec}
          onChange={(codec) => onUpdateStream({ codec })}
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
            <div className="text-sm font-medium text-[#F4F6FA]">Chất lượng hình ảnh</div>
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
            onChange={onQualityPresetChange}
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
                  <span className="text-[#9BA3B8]">Băng thông tối đa thủ công</span>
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
                    onUpdateStream({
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
                      <span className="text-[#ECEEF2]">{probeResult.rtt_ms} ms</span>
                      <span className="text-[#5C6274]">·</span>
                      <span className="text-[#9BA3B8]">Dao động {probeResult.jitter_ms} ms</span>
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
                    onClick={onApplyRecommendation}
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
          <div className="text-sm font-medium text-[#F4F6FA]">Hiển thị thông số luồng</div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Hiển thị gọn FPS, Mbps và độ trễ ở góc trên cửa sổ khi kết nối.
          </p>
        </div>
        <Switch
          checked={ss.show_hud}
          onChange={(show_hud) => onUpdateStream({ show_hud })}
          ariaLabel="Bật hiển thị thông số luồng"
        />
      </div>
    </motion.div>
  );
};
