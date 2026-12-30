import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowRight, UserPlus, X } from "lucide-react";
import { modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface ConnectInviteModalProps {
  open: boolean;
  onClose: () => void;
  onConnect: (hostDeviceId: string, inviteCode: string) => void;
}

export const ConnectInviteModal: React.FC<ConnectInviteModalProps> = ({
  open,
  onClose,
  onConnect,
}) => {
  const [hostDeviceId, setHostDeviceId] = useState("");
  const [inviteCode, setInviteCode] = useState("");
  const [error, setError] = useState<string | null>(null);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const cleanHost = hostDeviceId.trim();
    const cleanCode = inviteCode.trim().toUpperCase();
    if (!cleanHost || !cleanCode) {
      setError("Vui lòng nhập đầy đủ mã máy chủ và mã mời.");
      return;
    }
    setError(null);
    onConnect(cleanHost, cleanCode);
    setHostDeviceId("");
    setInviteCode("");
    onClose();
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="connect-invite-backdrop"
          variants={modalBackdropVariants}
          initial="hidden"
          animate="visible"
          exit="exit"
          onClick={onClose}
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
        >
          <motion.div
            variants={modalPanelVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-modal="true"
            aria-labelledby="connect-invite-title"
            className="w-full max-w-[440px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
          >
            <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
              <div className="flex items-center gap-3">
                <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-[#1D2231] text-[#8CA6FF]">
                  <UserPlus className="h-4 w-4" />
                </div>
                <div>
                  <h2 id="connect-invite-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                    Kết nối bằng mã mời
                  </h2>
                  <p className="text-xs text-[#8B90A0]">
                    Truy cập máy tính bạn bè theo quyền đã cấp
                  </p>
                </div>
              </div>
              <button
                type="button"
                onClick={onClose}
                className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2]"
                aria-label="Đóng"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <form onSubmit={handleSubmit} className="p-6 space-y-4">
              <div>
                <label htmlFor="connect-host-id" className="block text-xs text-[#8B90A0] mb-1.5">
                  Mã máy chủ
                </label>
                <input
                  id="connect-host-id"
                  type="text"
                  value={hostDeviceId}
                  onChange={(e) => {
                    setHostDeviceId(e.target.value);
                    setError(null);
                  }}
                  placeholder="VD: win-desktop-khoa"
                  className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs text-[#F4F6FA] placeholder:text-[#5C6274] focus:outline-none"
                />
              </div>

              <div>
                <label htmlFor="connect-invite-code" className="block text-xs text-[#8B90A0] mb-1.5">
                  Mã mời
                </label>
                <input
                  id="connect-invite-code"
                  type="text"
                  value={inviteCode}
                  onChange={(e) => {
                    setInviteCode(e.target.value.toUpperCase());
                    setError(null);
                  }}
                  placeholder="VD: AETH-7492-KX"
                  className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs tracking-wider text-[#F4F6FA] placeholder:text-[#5C6274] placeholder:tracking-normal focus:outline-none"
                />
              </div>

              {error && <p className="text-xs text-[#FCA5A5]">{error}</p>}

              <div className="pt-2 flex items-center justify-end gap-2.5">
                <button
                  type="button"
                  onClick={onClose}
                  className="cursor-pointer rounded-xl px-4 py-2 text-xs text-[#8B90A0] hover:text-[#ECEEF2]"
                >
                  Hủy
                </button>
                <button
                  type="submit"
                  className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2 text-xs font-medium text-[#0B0C0F]"
                >
                  Kết nối
                  <ArrowRight className="h-3.5 w-3.5" />
                </button>
              </div>
            </form>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
