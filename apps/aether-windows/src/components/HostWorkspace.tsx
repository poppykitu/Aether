import React from "react";
import { motion } from "motion/react";
import { KeyRound, QrCode, Smartphone, UserPlus } from "lucide-react";
import type {
  DeviceRecord,
  DisplayInfo,
  UiStateSnapshot,
  UpdateSettingsPayload,
} from "../types/aether";
import { HostStatusBanner } from "./HostStatusBanner";
import { MacCapabilitiesCard } from "./settings/MacCapabilitiesCard";
import { viewTransitionVariants } from "../lib/motion";
import { isMacOS } from "../lib/platform";

interface HostWorkspaceProps {
  state: UiStateSnapshot;
  displays: DisplayInfo[];
  pairedControllers: DeviceRecord[];
  onOpenPinModal: () => void;
  onOpenPairModal: () => void;
  onOpenInviteModal: () => void;
  onToggleHost: () => void;
  onDisconnectSession: (sessionId: number) => void;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
}

export const HostWorkspace: React.FC<HostWorkspaceProps> = ({
  state,
  displays,
  pairedControllers,
  onOpenPinModal,
  onOpenPairModal,
  onOpenInviteModal,
  onToggleHost,
  onDisconnectSession,
  onUpdateSettings,
}) => (
  <motion.div
    key="view-host"
    variants={viewTransitionVariants}
    initial="hidden"
    animate="visible"
    exit="exit"
    className="space-y-7"
  >
    <div className="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
          Quản lý Host
        </h1>
        <p className="mt-1 text-xs text-[#8B90A0]">
          {isMacOS
            ? `Thông tin trạng thái thiết bị ${state.device_name} và các thiết bị đã ghép nối`
            : `Điều khiển tiến trình phát hình và phiên truy cập vào máy ${state.device_name}`}
        </p>
      </div>

      <div className="flex items-center gap-2 shrink-0">
        {!isMacOS && (
          <button
            type="button"
            onClick={onOpenPinModal}
            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
          >
            <KeyRound className="h-3.5 w-3.5 text-[#A5B8FF]" />
            Pair PIN
          </button>
        )}
        <button
          type="button"
          onClick={onOpenPairModal}
          className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
        >
          <QrCode className="h-3.5 w-3.5 text-[#8B90A0]" />
          Ghép thiết bị
        </button>
        <button
          type="button"
          onClick={onOpenInviteModal}
          className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
        >
          <UserPlus className="h-3.5 w-3.5 text-[#8B90A0]" />
          Mời bạn bè
        </button>
      </div>
    </div>

    <HostStatusBanner
      state={state}
      displays={displays}
      onToggleHost={onToggleHost}
      onDisconnectSession={onDisconnectSession}
      onTogglePrivacyBlank={() =>
        onUpdateSettings(
          {
            stream_settings: {
              ...state.stream_settings,
              privacy_blank_monitors: !(state.stream_settings.privacy_blank_monitors ?? false),
            },
          },
          "Đã cập nhật ẩn màn hình riêng tư",
        )
      }
      onToggleHostAudio={() =>
        onUpdateSettings(
          {
            stream_settings: {
              ...state.stream_settings,
              audio_enabled: !(state.stream_settings.audio_enabled ?? true),
            },
          },
          "Đã cập nhật truyền âm thanh",
        )
      }
    />

    {isMacOS && (
      <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden">
        <MacCapabilitiesCard />
      </div>
    )}

    <section className="space-y-3.5">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold text-[#E4E7F0]">
            Thiết bị điều khiển đã ghép nối
          </h2>
          <p className="mt-0.5 text-xs text-[#7E8496]">
            Điện thoại và thiết bị di động trong cùng tài khoản Aether
          </p>
        </div>
        <span className="font-mono text-xs text-[#6E7485] tabular-nums">
          {pairedControllers.length} thiết bị
        </span>
      </div>

      {pairedControllers.length === 0 ? (
        <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] px-6 py-8 flex flex-col sm:flex-row items-center justify-between gap-4">
          <div className="space-y-1 text-center sm:text-left">
            <p className="text-sm text-[#AEB4C4]">
              Chưa có thiết bị điều khiển nào trực tuyến
            </p>
            <p className="text-xs text-[#7E8496]">
              Quét mã QR từ ứng dụng Aether Android để liên kết điện thoại của bạn.
            </p>
          </div>
          <button
            type="button"
            onClick={onOpenPairModal}
            className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#1D2231] hover:bg-[#6B8AFF] text-[#ECEEF2] hover:text-[#0B0C0F] px-4 py-2 text-xs font-semibold transition-colors whitespace-nowrap shrink-0"
          >
            <QrCode className="h-3.5 w-3.5" />
            Ghép điện thoại
          </button>
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {pairedControllers.map((device) => (
            <div
              key={device.device_id}
              className="flex items-center justify-between gap-4 rounded-2xl bg-[#13151B] border border-white/[0.06] px-4 py-3.5"
            >
              <div className="flex items-center gap-3.5 min-w-0">
                <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-[#1A1D26] text-[#8CA6FF]">
                  <Smartphone className="h-4 w-4" strokeWidth={1.8} />
                </div>
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-sm font-medium text-[#F4F6FA] truncate">
                      {device.device_name || device.device_id}
                    </span>
                    <span className="h-1.5 w-1.5 rounded-full shrink-0 bg-[#34D399]" />
                  </div>
                  <div className="mt-0.5 text-xs text-[#8B90A0] font-mono truncate">
                    {device.device_id}
                  </div>
                </div>
              </div>
              <span className="text-xs text-[#6EE7B7] shrink-0">Trực tuyến</span>
            </div>
          ))}
        </div>
      )}
    </section>
  </motion.div>
);
