import React, { useState } from "react";
import { motion } from "motion/react";
import { Check, Copy } from "lucide-react";
import type { UiStateSnapshot, UpdateSettingsPayload } from "../../types/aether";
import { Switch } from "../UiPrimitives";
import { MacCapabilitiesCard } from "./MacCapabilitiesCard";
import { WindowsServiceRows } from "./WindowsServiceRows";
import { AppUpdateRow } from "./AppUpdateRow";
import { viewTransitionVariants } from "../../lib/motion";
import { isMacOS, osLabel } from "../../lib/platform";

interface SettingsSystemTabProps {
  state: UiStateSnapshot;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
}

export const SettingsSystemTab: React.FC<SettingsSystemTabProps> = ({
  state,
  onUpdateSettings,
}) => {
  const [copiedId, setCopiedId] = useState(false);

  const handleCopyDeviceId = () => {
    navigator.clipboard?.writeText(state.device_id).catch(() => {});
    setCopiedId(true);
    window.setTimeout(() => setCopiedId(false), 1600);
  };

  return (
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
              Khởi động cùng {osLabel}
            </div>
            <p className="mt-1 text-xs text-[#8B90A0]">
              {isMacOS
                ? "Tự động mở Aether khi đăng nhập macOS (qua LaunchAgent người dùng)."
                : "Tự động mở Aether khi đăng nhập Windows."}
            </p>
          </div>
          <Switch
            checked={state.auto_start}
            onChange={(auto_start) =>
              onUpdateSettings({ auto_start }, `Đã cập nhật khởi động cùng ${osLabel}`)
            }
            ariaLabel={`Khởi động cùng ${osLabel}`}
          />
        </div>

        {isMacOS ? (
          <MacCapabilitiesCard />
        ) : (
          <WindowsServiceRows state={state} onUpdateSettings={onUpdateSettings} />
        )}

        <div className="p-6 flex items-center justify-between gap-4">
          <div className="max-w-md">
            <div className="text-sm font-medium text-[#F4F6FA]">
              Thu gọn xuống {isMacOS ? "thanh menu (Menu Bar)" : "khay hệ thống"} khi bấm đóng
            </div>
            <p className="mt-1 text-xs text-[#8B90A0]">
              Giữ Aether chạy nền sẵn sàng mở lại bất cứ lúc nào từ {isMacOS ? "Dock / Menu Bar" : "khay hệ thống"}.
            </p>
          </div>
          <Switch
            checked={state.minimize_to_tray}
            onChange={(minimize_to_tray) =>
              onUpdateSettings({ minimize_to_tray }, "Đã lưu tùy chọn thu gọn")
            }
            ariaLabel="Thu gọn khi đóng cửa sổ"
          />
        </div>

        <AppUpdateRow />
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
              Mã thiết bị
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
                aria-label="Sao chép mã thiết bị"
              >
                {copiedId ? <Check className="h-4 w-4 text-[#34D399]" /> : <Copy className="h-4 w-4" />}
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
  );
};
