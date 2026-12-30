import React from "react";
import { motion } from "motion/react";
import { Check } from "lucide-react";
import type {
  DeviceMode,
  DisplayInfo,
  HostRenderScale,
  StreamSettings,
  VddResolution,
} from "../../types/aether";
import { SegmentedControl, Switch } from "../UiPrimitives";
import { SPRING_SNAPPY, viewTransitionVariants } from "../../lib/motion";
import { isMacOS, osLabel } from "../../lib/platform";

interface SettingsGeneralTabProps {
  deviceMode: DeviceMode;
  ss: StreamSettings;
  displays: DisplayInfo[];
  onChangeMode: (mode: DeviceMode) => void;
  onUpdateStream: (patch: Partial<StreamSettings>, toastLabel?: string) => void;
}

export const SettingsGeneralTab: React.FC<SettingsGeneralTabProps> = ({
  deviceMode,
  ss,
  displays,
  onChangeMode,
  onUpdateStream,
}) => {
  const renderScale: HostRenderScale = ss.render_scale ?? "auto";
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
            {isMacOS
              ? "Trên macOS hiện hỗ trợ chế độ Client native (Metal + VideoToolbox) để điều khiển Windows Host."
              : `Chọn vai trò cho máy ${osLabel} hiện tại: nhận điều khiển, đi điều khiển máy khác hoặc cả hai.`}
          </p>
        </div>
        <SegmentedControl<DeviceMode>
          ariaLabel="Chế độ hoạt động"
          value={deviceMode}
          onChange={onChangeMode}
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
              Yêu cầu màn hình ảo VDD khi kết nối
            </div>
            <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed">
              Tạo màn hình ảo khớp độ phân giải và tần số quét thiết bị khách trên Windows Host, tránh méo tỉ lệ.
            </p>
          </div>
          <Switch
            checked={ss.use_vdd}
            onChange={(use_vdd) => onUpdateStream({ use_vdd })}
            ariaLabel="Bật màn hình ảo VDD"
          />
        </div>

        {ss.use_vdd ? (
          <div className="pt-4 border-t border-white/[0.05] space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-4">
              <div>
                <div className="text-sm text-[#ECEEF2]">Độ phân giải luồng / VDD</div>
                <p className="mt-0.5 text-xs text-[#7E8496]">
                  Chọn Gốc để tự động khớp đúng độ phân giải máy {osLabel}
                </p>
              </div>
              <SegmentedControl<VddResolution>
                ariaLabel="Độ phân giải VDD"
                value={ss.resolution}
                onChange={(resolution) => onUpdateStream({ resolution })}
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
                  <div className="text-sm text-[#ECEEF2]">Tỉ lệ luồng phát</div>
                  <p className="mt-0.5 text-xs text-[#7E8496] leading-relaxed">
                    Giữ nguyên không gian màn hình Host, chỉ thu nhỏ khung hình trước khi truyền qua mạng.
                  </p>
                </div>
                <SegmentedControl<HostRenderScale>
                  ariaLabel="Tỉ lệ luồng phát phía Host"
                  value={renderScale}
                  onChange={(render_scale) => onUpdateStream({ render_scale })}
                  options={[
                    { value: "auto", label: "Tự động" },
                    { value: "100", label: "100%" },
                    { value: "75", label: "75%" },
                    { value: "50", label: "50%" },
                  ]}
                />
              </div>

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
                      <span className="text-[#8B90A0]">Màn hình gốc</span>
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
                        ? "Truyền nguyên độ phân giải gốc, ưu tiên độ nét tối đa."
                        : `Giảm ~${pixelReductionPct}% điểm ảnh mã hóa & băng thông.`}
                    </p>
                  </div>
                </div>
              </div>
            </div>

            {!isMacOS && (
              <>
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
                      onUpdateStream({ privacy_blank_monitors })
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
                      Tạm bật bàn phím ảo tự động &amp; chế độ Tablet khi đang truyền phát, tự khôi phục khi ngắt phiên.
                    </p>
                  </div>
                  <Switch
                    checked={ss.auto_tablet_mode ?? false}
                    onChange={(auto_tablet_mode) =>
                      onUpdateStream({ auto_tablet_mode })
                    }
                    ariaLabel="Tự động ép chế độ Tablet"
                  />
                </div>
              </>
            )}
          </div>
        ) : (
          <div className="pt-4 border-t border-white/[0.05] space-y-3">
            <div className="text-xs font-medium text-[#9BA3B8]">
              Màn hình nhận diện trên {osLabel}
            </div>
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              {displays.map((disp) => {
                const selected = (ss.output_index ?? 0) === disp.index;
                return (
                  <button
                    key={disp.index}
                    type="button"
                    onClick={() => onUpdateStream({ output_index: disp.index })}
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
                      {selected && <Check className="h-4 w-4 text-[#6B8AFF] shrink-0" />}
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
          <div className="text-sm font-medium text-[#F4F6FA]">Âm thanh hệ thống</div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            {isMacOS
              ? "Phát âm thanh stereo từ Windows Host qua CoreAudio AudioQueue độ trễ thấp."
              : "Phát âm thanh hệ thống sang thiết bị khách kèm hỗ trợ nhận micro 2 chiều."}
          </p>
        </div>
        <Switch
          checked={ss.audio_enabled ?? true}
          onChange={(audio_enabled) => onUpdateStream({ audio_enabled })}
          ariaLabel="Bật truyền âm thanh"
        />
      </div>
    </motion.div>
  );
};
