import React, { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Loader2, RefreshCw, Shield } from "lucide-react";
import type { UiStateSnapshot, UpdateSettingsPayload } from "../../types/aether";
import { Switch } from "../UiPrimitives";

interface WindowsServiceRowsProps {
  state: UiStateSnapshot;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
}

export const WindowsServiceRows: React.FC<WindowsServiceRowsProps> = ({
  state,
  onUpdateSettings,
}) => {
  const [relaunchingAdmin, setRelaunchingAdmin] = useState(false);
  const [relaunchError, setRelaunchError] = useState<string | null>(null);
  const [serviceBusy, setServiceBusy] = useState(false);
  const [serviceError, setServiceError] = useState<string | null>(null);

  const handleRelaunchAsAdmin = async () => {
    setRelaunchError(null);
    setRelaunchingAdmin(true);
    try {
      await invoke("relaunch_as_admin");
    } catch (err) {
      setRelaunchError(err instanceof Error ? err.message : String(err));
      setRelaunchingAdmin(false);
    }
  };

  const handleServiceAction = async (
    command: "install_system_service" | "restart_system_service" | "uninstall_system_service",
  ) => {
    setServiceError(null);
    setServiceBusy(true);
    try {
      await invoke(command);
    } catch (err) {
      setServiceError(err instanceof Error ? err.message : String(err));
    } finally {
      setServiceBusy(false);
    }
  };

  return (
    <>
      <div className="p-6 flex items-center justify-between gap-4">
        <div className="max-w-md">
          <div className="text-sm font-medium text-[#F4F6FA]">
            Khởi động cùng Windows với quyền Admin
          </div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Chạy Host ở quyền Administrator qua Task Scheduler để điều khiển được các game/launcher yêu cầu quyền Admin.
          </p>
        </div>
        <Switch
          checked={state.auto_start_admin}
          onChange={(auto_start_admin) =>
            onUpdateSettings(
              {
                auto_start_admin,
                auto_start: auto_start_admin ? true : state.auto_start,
              },
              auto_start_admin
                ? "Đã bật tự khởi động với quyền Admin"
                : "Đã tắt tự khởi động quyền Admin",
            )
          }
          ariaLabel="Khởi động cùng Windows với quyền Admin"
        />
      </div>

      <div className="p-6 flex items-center justify-between gap-4">
        <div className="max-w-md">
          <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
            <span>Chạy nền cấp hệ thống (Service SYSTEM)</span>
            {state.service_running ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 border border-emerald-500/25">
                <Shield className="w-3 h-3" />
                Đang chạy (SYSTEM)
              </span>
            ) : state.service_installed ? (
              <span className="inline-flex items-center rounded-full bg-amber-500/10 px-2.5 py-0.5 text-[11px] font-medium text-amber-300 border border-amber-500/20">
                Đã cài (chưa chạy)
              </span>
            ) : (
              <span className="inline-flex items-center rounded-full bg-white/5 px-2.5 py-0.5 text-[11px] font-medium text-[#8B90A0] border border-white/10">
                Chưa cài đặt
              </span>
            )}
          </div>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Chạy Host dưới quyền LocalSystem ngay khi bật máy để capture và điều khiển UAC, màn hình khóa và mọi app Admin.
          </p>
          {serviceError && <p className="mt-2 text-xs text-rose-400">{serviceError}</p>}
        </div>
        <div className="shrink-0 flex items-center gap-2">
          {state.service_running ? (
            <button
              type="button"
              disabled={serviceBusy}
              onClick={() => handleServiceAction("restart_system_service")}
              className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-white/5 hover:bg-white/10 disabled:opacity-50 border border-white/15 px-3.5 py-2 text-xs font-medium text-[#F4F6FA] transition-colors cursor-pointer"
            >
              {serviceBusy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
              <span>Khởi động lại</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={serviceBusy}
              onClick={() => handleServiceAction("install_system_service")}
              className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-emerald-500/15 hover:bg-emerald-500/25 disabled:opacity-50 border border-emerald-400/30 px-4 py-2 text-xs font-medium text-emerald-200 transition-colors cursor-pointer"
            >
              {serviceBusy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Shield className="w-3.5 h-3.5" />}
              <span>{state.service_installed ? "Bật lại Service" : "Cài đặt & Bật Service SYSTEM"}</span>
            </button>
          )}
          {state.service_installed && (
            <button
              type="button"
              disabled={serviceBusy}
              onClick={() => handleServiceAction("uninstall_system_service")}
              className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-rose-500/10 hover:bg-rose-500/20 disabled:opacity-50 border border-rose-400/25 px-4 py-2 text-xs font-medium text-rose-200 transition-colors cursor-pointer"
            >
              <Shield className="w-3.5 h-3.5" />
              <span>Gỡ Service hệ thống</span>
            </button>
          )}
        </div>
      </div>

      <div className="p-6 flex items-center justify-between gap-4">
        <div className="max-w-md">
          <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
            <span>Quyền phiên hiện tại</span>
            <span
              className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-medium border ${
                state.is_admin
                  ? "bg-emerald-500/15 text-emerald-300 border-emerald-500/25"
                  : "bg-amber-500/10 text-amber-300 border-amber-500/20"
              }`}
            >
              {state.is_admin ? "Đang chạy quyền Admin" : "Quyền thường (User)"}
            </span>
          </div>
          {relaunchError && <p className="mt-2 text-xs text-rose-400">{relaunchError}</p>}
        </div>
        {!state.is_admin && (
          <button
            type="button"
            disabled={relaunchingAdmin}
            onClick={handleRelaunchAsAdmin}
            className="shrink-0 inline-flex items-center gap-2 rounded-xl bg-indigo-500/15 hover:bg-indigo-500/25 disabled:opacity-50 border border-indigo-400/30 px-4 py-2 text-xs font-medium text-indigo-200 transition-colors cursor-pointer"
          >
            {relaunchingAdmin ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Shield className="w-3.5 h-3.5" />}
            <span>Khởi động lại với quyền Admin</span>
          </button>
        )}
      </div>
    </>
  );
};
