import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, KeyRound, RefreshCw, X } from "lucide-react";
import { Switch } from "./UiPrimitives";
import { modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface LanPinModalProps {
  open: boolean;
  enabled: boolean;
  pin: string | null;
  onToggleEnabled: (next: boolean) => void;
  onRegenerate: () => void;
  onClose: () => void;
}

export const LanPinModal: React.FC<LanPinModalProps> = ({
  open,
  enabled,
  pin,
  onToggleEnabled,
  onRegenerate,
  onClose,
}) => {
  const [copied, setCopied] = useState(false);

  const handleCopy = () => {
    if (!pin) return;
    navigator.clipboard?.writeText(pin).catch(() => {});
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1600);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="lan-pin-backdrop"
          variants={modalBackdropVariants}
          initial="hidden"
          animate="visible"
          exit="exit"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="lan-pin-title"
          onClick={onClose}
        >
          <motion.div
            variants={modalPanelVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="w-full max-w-[400px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
              <div className="flex items-center gap-2">
                <KeyRound className="h-4 w-4 text-[#A5B8FF]" />
                <h2 id="lan-pin-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                  Pair PIN (LAN trực tiếp)
                </h2>
              </div>
              <button
                type="button"
                onClick={onClose}
                className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
                aria-label="Đóng"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="px-6 py-6 space-y-5">
              <div className="flex items-center justify-between gap-4">
                <div>
                  <div className="text-xs font-medium text-[#F4F6FA]">
                    Cho phép kết nối LAN trực tiếp
                  </div>
                  <div className="mt-0.5 text-[11px] text-[#8B90A0]">
                    Khóa IP 60 giây nếu nhập sai PIN 3 lần
                  </div>
                </div>
                <Switch
                  checked={enabled}
                  onChange={onToggleEnabled}
                  ariaLabel="Bật bảo vệ PIN LAN"
                />
              </div>

              {enabled && pin ? (
                <div className="rounded-2xl bg-[#0D0F14] border border-white/[0.07] px-5 py-5 text-center space-y-4">
                  <div className="text-[11px] uppercase tracking-wider text-[#8B90A0]">
                    Mã PIN ghép nối nội bộ
                  </div>
                  <div className="font-mono text-3xl font-bold tracking-[0.25em] text-[#A5B8FF] tabular-nums">
                    {pin.slice(0, 3)} {pin.slice(3)}
                  </div>
                  <div className="flex items-center justify-center gap-2.5 pt-1">
                    <button
                      type="button"
                      onClick={handleCopy}
                      className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-white/[0.06] hover:bg-white/[0.1] px-3.5 py-2 text-xs font-medium text-[#ECEEF2] transition-colors"
                    >
                      {copied ? (
                        <Check className="h-3.5 w-3.5 text-[#34D399]" />
                      ) : (
                        <Copy className="h-3.5 w-3.5" />
                      )}
                      {copied ? "Đã chép" : "Sao chép"}
                    </button>
                    <button
                      type="button"
                      onClick={onRegenerate}
                      className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-white/[0.06] hover:bg-white/[0.1] px-3.5 py-2 text-xs font-medium text-[#ECEEF2] transition-colors"
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      Đổi mã PIN
                    </button>
                  </div>
                </div>
              ) : (
                <div className="rounded-xl bg-white/[0.03] border border-white/[0.06] px-4 py-4 text-center text-xs text-[#8B90A0]">
                  {enabled
                    ? "Bật dịch vụ Host để tạo mã PIN LAN 6 số."
                    : "Kết nối LAN trực tiếp qua PIN đang tắt."}
                </div>
              )}
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
