import React, { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Monitor, ShieldCheck } from "lucide-react";
import type { PendingApproval } from "../types/aether";
import { modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface ApprovalModalProps {
  approval: PendingApproval | null;
  onRespond: (requestId: number, allow: boolean, remember: boolean) => void;
}

export const ApprovalModal: React.FC<ApprovalModalProps> = ({
  approval,
  onRespond,
}) => {
  const [secondsLeft, setSecondsLeft] = useState(20);
  const [rememberDevice, setRememberDevice] = useState(false);

  useEffect(() => {
    if (!approval) return;
    setSecondsLeft(20);
    setRememberDevice(false);
  }, [approval]);

  useEffect(() => {
    if (!approval) return;
    if (secondsLeft <= 0) {
      onRespond(approval.request_id, false, false);
      return;
    }
    const id = window.setTimeout(() => setSecondsLeft((s) => s - 1), 1000);
    return () => window.clearTimeout(id);
  }, [approval, secondsLeft, onRespond]);

  const progressPct = (secondsLeft / 20) * 100;

  return (
    <AnimatePresence>
      {approval && (
        <motion.div
          key="approval-backdrop"
          variants={modalBackdropVariants}
          initial="hidden"
          animate="visible"
          exit="exit"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="approval-title"
        >
          <motion.div
            variants={modalPanelVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="w-full max-w-[440px] rounded-2xl bg-[#14161D] border border-white/[0.09] overflow-hidden shadow-2xl"
          >
            {/* Countdown bar */}
            <div className="h-1 w-full bg-[#1F222C]">
              <div
                className={`h-full transition-all duration-1000 ease-linear ${
                  secondsLeft <= 5 ? "bg-[#F87171]" : "bg-[#6B8AFF]"
                }`}
                style={{ width: `${progressPct}%` }}
              />
            </div>

            <div className="p-6">
              <div className="flex items-center gap-3.5">
                <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-[#1C1F28] text-[#ECEEF2]">
                  <Monitor className="h-5 w-5" />
                </div>
                <div>
                  <h2 id="approval-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                    Yêu cầu kết nối tới máy này
                  </h2>
                  <p className="mt-0.5 text-xs text-[#8B90A0]">
                    Tự động từ chối sau{" "}
                    <span className="font-mono font-medium text-[#F4F6FA] tabular-nums">
                      {secondsLeft}s
                    </span>
                  </p>
                </div>
              </div>

              <div className="mt-5 space-y-2.5 border-y border-white/[0.06] py-4 text-xs">
                <div className="flex items-center justify-between gap-4">
                  <span className="text-[#7E8496]">Thiết bị khách</span>
                  <span className="font-medium text-[#F4F6FA] truncate">
                    {approval.from_device}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-[#7E8496]">Tài khoản</span>
                  <span className="font-mono text-[#C8CDD9] truncate">
                    {approval.from_user}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-4">
                  <span className="text-[#7E8496]">Quyền yêu cầu</span>
                  <span className="text-[#C8CDD9] text-right">
                    {approval.perms_label || "Xem màn hình"}
                  </span>
                </div>
              </div>

              <label className="mt-4 flex items-center gap-3 cursor-pointer select-none">
                <input
                  type="checkbox"
                  checked={rememberDevice}
                  onChange={(e) => setRememberDevice(e.target.checked)}
                  className="h-4 w-4 rounded border-white/20 bg-[#1C1F28] accent-[#6B8AFF]"
                />
                <span className="text-xs text-[#C8CDD9] inline-flex items-center gap-1.5">
                  <ShieldCheck className="h-3.5 w-3.5 text-[#8B90A0]" />
                  Ghi nhớ thiết bị này cho những lần kết nối sau
                </span>
              </label>

              <div className="mt-6 grid grid-cols-2 gap-3">
                <button
                  type="button"
                  onClick={() => onRespond(approval.request_id, false, false)}
                  className="cursor-pointer rounded-xl bg-[#1C1F28] hover:bg-[#252936] border border-white/[0.07] px-4 py-2.5 text-xs font-medium text-[#D8DCE6] transition-colors"
                >
                  Từ chối
                </button>
                <button
                  type="button"
                  onClick={() => onRespond(approval.request_id, true, rememberDevice)}
                  className="cursor-pointer rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2.5 text-xs font-medium text-[#0B0C0F] transition-colors"
                >
                  Cho phép
                </button>
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
