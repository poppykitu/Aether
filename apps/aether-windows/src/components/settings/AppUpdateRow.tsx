import React, { useEffect, useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { CheckCircle2, Download, ExternalLink, Loader2, RefreshCw } from "lucide-react";
import { aetherApi } from "../../api/tauri";
import type { UpdateInfo } from "../../types/aether";

export const AppUpdateRow: React.FC = () => {
  const [version, setVersion] = useState("...");
  const [info, setInfo] = useState<UpdateInfo | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    aetherApi.getAppVersion().then(setVersion).catch(() => {});
  }, []);

  const handleCheck = async () => {
    setError(null);
    setStatusMsg(null);
    setChecking(true);
    try {
      const res = await aetherApi.checkForUpdate();
      setInfo(res);
      if (!res.update_available) {
        setStatusMsg(`Đang dùng phiên bản mới nhất (v${res.current_version}).`);
      }
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setChecking(false);
    }
  };

  const handleInstall = async () => {
    if (!info?.asset_url || !info.asset_name) return;
    setError(null);
    setStatusMsg("Đang tải và xác minh SHA-256...");
    setInstalling(true);
    try {
      const msg = await aetherApi.downloadAndInstallUpdate(info);
      setStatusMsg(msg);
    } catch (e) {
      setStatusMsg(null);
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setInstalling(false);
    }
  };

  return (
    <div className="p-6 flex items-center justify-between gap-4">
      <div className="max-w-md">
        <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2 flex-wrap">
          <span>Cập nhật ứng dụng</span>
          <span className="inline-flex items-center rounded-full bg-white/5 px-2.5 py-0.5 text-[11px] font-mono text-[#9BA3B8] border border-white/10">
            v{version}
          </span>
          {info?.update_available && (
            <span className="inline-flex items-center gap-1 rounded-full bg-[#6B8AFF]/15 px-2.5 py-0.5 text-[11px] font-medium text-[#9DB2FF] border border-[#6B8AFF]/30">
              Có bản mới v{info.latest_version}
            </span>
          )}
          {info && !info.update_available && (
            <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 border border-emerald-500/25">
              <CheckCircle2 className="w-3 h-3" />
              Mới nhất
            </span>
          )}
        </div>
        <p className="mt-1 text-xs text-[#8B90A0]">
          Tự động kiểm tra GitHub Releases mỗi khi mở ứng dụng. Tải về được xác minh SHA-256 trước khi chạy trình cập nhật.
        </p>
        {statusMsg && <p className="mt-2 text-xs text-emerald-300">{statusMsg}</p>}
        {error && <p className="mt-2 text-xs text-rose-400">{error}</p>}
      </div>

      <div className="shrink-0 flex items-center gap-2">
        {info?.update_available && info.asset_url && (
          <button
            type="button"
            disabled={installing}
            onClick={handleInstall}
            className="inline-flex items-center gap-2 rounded-xl bg-[#6B8AFF] hover:bg-[#5B7BFF] disabled:opacity-60 px-3.5 py-2 text-xs font-semibold text-[#0B0C0F] transition-colors cursor-pointer"
          >
            {installing ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Download className="w-3.5 h-3.5" />}
            <span>Cập nhật lên v{info.latest_version}</span>
          </button>
        )}
        {info?.release_url && info.update_available && (
          <button
            type="button"
            onClick={() => openUrl(info.release_url).catch(() => {})}
            className="inline-flex items-center justify-center rounded-xl bg-white/5 hover:bg-white/10 border border-white/15 p-2 text-[#C8CDD9] transition-colors cursor-pointer"
            title="Xem ghi chú phát hành"
            aria-label="Xem ghi chú phát hành"
          >
            <ExternalLink className="w-3.5 h-3.5" />
          </button>
        )}
        <button
          type="button"
          disabled={checking || installing}
          onClick={handleCheck}
          className="inline-flex items-center gap-2 rounded-xl bg-white/5 hover:bg-white/10 disabled:opacity-50 border border-white/15 px-3.5 py-2 text-xs font-medium text-[#F4F6FA] transition-colors cursor-pointer"
        >
          {checking ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
          <span>Kiểm tra</span>
        </button>
      </div>
    </div>
  );
};
