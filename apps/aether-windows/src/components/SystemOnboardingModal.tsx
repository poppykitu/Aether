import React from "react";
import { AnimatePresence, motion } from "motion/react";
import { RefreshCw, Shield } from "lucide-react";
import { EASE_SMOOTH } from "../lib/motion";

interface SystemOnboardingModalProps {
  open: boolean;
  busy: boolean;
  error: string | null;
  onDismiss: () => void;
  onAccept: () => void;
}

export const SystemOnboardingModal: React.FC<SystemOnboardingModalProps> = ({
  open,
  busy,
  error,
  onDismiss,
  onAccept,
}) => (
  <AnimatePresence>
    {open && (
      <motion.div
        initial={{ opacity: 0 }}
        animate={{ opacity: 1 }}
        exit={{ opacity: 0 }}
        className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
      >
        <motion.div
          initial={{ opacity: 0, scale: 0.96, y: 8 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          exit={{ opacity: 0, scale: 0.96, y: 8 }}
          transition={{ duration: 0.2, ease: EASE_SMOOTH }}
          className="w-full max-w-md rounded-2xl bg-[#13151C] border border-white/[0.1] p-6 shadow-2xl"
        >
          <div className="flex items-center gap-3">
            <div className="w-10 h-10 rounded-xl bg-emerald-500/15 border border-emerald-400/25 flex items-center justify-center text-emerald-300">
              <Shield className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-semibold text-[#F4F6FA]">
                Thiết lập tự động một lần
              </h2>
              <p className="text-xs text-[#8B90A0]">Chỉ hỏi duy nhất lần mở đầu tiên</p>
            </div>
          </div>
          <p className="mt-4 text-xs leading-relaxed text-[#C2C7D6]">
            Bật dịch vụ hệ thống (<span className="text-[#F4F6FA] font-medium">Service SYSTEM</span>) và tự khởi động cùng Windows với quyền Admin để các lần sau mọi thứ chạy hoàn toàn tự động:
          </p>
          <ul className="mt-3 space-y-1.5 text-xs text-[#A3A9BC]">
            <li>• Tự chạy ngay khi bật máy (kể cả chưa mở khóa Windows)</li>
            <li>• Capture & điều khiển được UAC, Lock Screen và app Admin</li>
            <li>• Tự động đồng bộ & khôi phục kết nối, không cần bấm lại</li>
          </ul>
          {error && <p className="mt-3 text-xs text-rose-400">{error}</p>}
          <div className="mt-6 flex items-center justify-end gap-2.5">
            <button
              type="button"
              disabled={busy}
              onClick={onDismiss}
              className="rounded-xl px-4 py-2 text-xs font-medium text-[#A3A9BC] hover:text-[#F4F6FA] hover:bg-white/5 transition-colors cursor-pointer"
            >
              Để sau
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onAccept}
              className="inline-flex items-center gap-2 rounded-xl bg-emerald-500/20 hover:bg-emerald-500/30 disabled:opacity-50 border border-emerald-400/35 px-4 py-2 text-xs font-medium text-emerald-200 transition-colors cursor-pointer"
            >
              {busy ? <RefreshCw className="w-3.5 h-3.5 animate-spin" /> : <Shield className="w-3.5 h-3.5" />}
              <span>Bật tự động</span>
            </button>
          </div>
        </motion.div>
      </motion.div>
    )}
  </AnimatePresence>
);
