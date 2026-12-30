import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, Monitor, RefreshCw, Trash2 } from "lucide-react";
import type { UiStateSnapshot, UpdateSettingsPayload } from "../../types/aether";
import { Switch } from "../UiPrimitives";
import { EASE_SMOOTH, viewTransitionVariants } from "../../lib/motion";

interface SettingsSecurityTabProps {
  state: UiStateSnapshot;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
  onRemoveTrustedDevice: (deviceId: string) => void;
  onRegeneratePin: () => void;
}

export const SettingsSecurityTab: React.FC<SettingsSecurityTabProps> = ({
  state,
  onUpdateSettings,
  onRemoveTrustedDevice,
  onRegeneratePin,
}) => {
  const [copiedPin, setCopiedPin] = useState(false);

  return (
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
  );
};
