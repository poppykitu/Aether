import React, { useEffect, useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Download, Loader2, X } from "lucide-react";
import { aetherApi } from "../api/tauri";
import type { UpdateInfo } from "../types/aether";
import { EASE_SMOOTH } from "../lib/motion";

interface UpdateBannerProps {
  onToast: (msg: string) => void;
}

export const UpdateBanner: React.FC<UpdateBannerProps> = ({ onToast }) => {
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const [installing, setInstalling] = useState(false);

  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      aetherApi
        .checkForUpdate()
        .then((res) => {
          if (active && res.update_available && res.asset_url && res.asset_name) {
            setInfo(res);
          }
        })
        .catch(() => {});
    }, 3000);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, []);

  const handleInstall = async () => {
    if (!info?.asset_url || !info.asset_name || installing) return;
    setInstalling(true);
    onToast(`Đang tải Aether v${info.latest_version} và xác minh SHA-256...`);
    try {
      const msg = await aetherApi.downloadAndInstallUpdate(info);
      onToast(msg);
      setDismissed(true);
    } catch (e) {
      onToast(e instanceof Error ? e.message : String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <AnimatePresence>
      {info && !dismissed && (
        <motion.div
          role="status"
          aria-live="polite"
          initial={{ opacity: 0, y: 12, scale: 0.96 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 10, scale: 0.96 }}
          transition={{ duration: 0.2, ease: EASE_SMOOTH }}
          className="fixed bottom-5 left-5 z-40 flex items-center gap-3 rounded-2xl bg-[#161923]/95 backdrop-blur-md border border-[#6B8AFF]/30 px-4 py-3 shadow-2xl"
        >
          <div className="min-w-0">
            <div className="text-xs font-semibold text-[#F4F6FA]">
              Có bản cập nhật Aether v{info.latest_version}
            </div>
            <div className="text-[11px] text-[#8B90A0]">
              Đang dùng v{info.current_version} · Xác minh SHA-256
            </div>
          </div>
          <button
            type="button"
            disabled={installing}
            onClick={handleInstall}
            className="inline-flex items-center gap-1.5 rounded-xl bg-[#6B8AFF] hover:bg-[#5B7BFF] disabled:opacity-60 px-3 py-1.5 text-xs font-semibold text-[#0B0C0F] transition-colors cursor-pointer shrink-0"
          >
            {installing ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Download className="w-3.5 h-3.5" />}
            <span>Cập nhật</span>
          </button>
          <button
            type="button"
            onClick={() => setDismissed(true)}
            className="rounded-lg p-1 text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors cursor-pointer"
            aria-label="Để sau"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
