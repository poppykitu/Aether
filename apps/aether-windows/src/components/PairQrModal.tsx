import React, { useEffect } from "react";
import { AnimatePresence, motion } from "motion/react";
import { X } from "lucide-react";
import type { ActivePairQr } from "../types/aether";
import { QrCodeBox } from "./QrCodeBox";
import { modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface PairQrModalProps {
  open: boolean;
  machineName: string;
  pairQr: ActivePairQr | null;
  onGenerate: () => void;
  onClose: () => void;
}

export const PairQrModal: React.FC<PairQrModalProps> = ({
  open,
  machineName,
  pairQr,
  onGenerate,
  onClose,
}) => {
  useEffect(() => {
    if (open && !pairQr) {
      onGenerate();
    }
  }, [open, pairQr, onGenerate]);

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="pair-qr-backdrop"
          variants={modalBackdropVariants}
          initial="hidden"
          animate="visible"
          exit="exit"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="pair-qr-title"
          onClick={onClose}
        >
          <motion.div
            variants={modalPanelVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="w-full max-w-[420px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
              <h2 id="pair-qr-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                Ghép nối điện thoại
              </h2>
              <button
                type="button"
                onClick={onClose}
                className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
                aria-label="Đóng"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="px-6 py-7 flex flex-col items-center text-center">
              <p className="text-xs leading-relaxed text-[#8B90A0] max-w-[310px]">
                Mở ứng dụng Aether trên Android và quét mã này để liên kết trực tiếp với{" "}
                <span className="text-[#ECEEF2] font-medium">{machineName}</span>.
              </p>

              <div className="mt-6">
                <QrCodeBox
                  payload={pairQr?.qr_payload ?? null}
                  expiresAtUnix={pairQr?.expires_at_unix ?? null}
                  loading={!pairQr}
                  error={null}
                  onRefresh={onGenerate}
                  size={196}
                />
              </div>

              <div className="mt-6 w-full pt-4 border-t border-white/[0.06] flex justify-end">
                <button
                  type="button"
                  onClick={onClose}
                  className="cursor-pointer rounded-xl px-4 py-2 text-xs font-medium text-[#8B90A0] hover:text-[#ECEEF2] transition-colors"
                >
                  Đóng
                </button>
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
