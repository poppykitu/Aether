import React from "react";
import { motion } from "motion/react";
import { ArrowUpRight, Monitor, PhoneOff, Smartphone } from "lucide-react";
import type { DeviceMode, DeviceRecord } from "../types/aether";
import { EASE_SMOOTH } from "../lib/motion";

interface DeviceCardProps {
  device: DeviceRecord;
  appMode: DeviceMode;
  isConnectedTarget: boolean;
  index?: number;
  onConnect: (device: DeviceRecord) => void;
  onDisconnect: () => void;
}

const WindowsLogoIcon: React.FC<{ className?: string }> = ({
  className = "h-3.5 w-3.5",
}) => (
  <svg
    viewBox="0 0 16 16"
    fill="currentColor"
    className={className}
    aria-hidden="true"
  >
    <path d="M1.5 2.5h5.8v5.2H1.5V2.5zm7.2 0h5.8v5.2H8.7V2.5zM1.5 9h5.8v4.5H1.5V9zm7.2 0h5.8v4.5H8.7V9z" />
  </svg>
);

export const DeviceCard: React.FC<DeviceCardProps> = ({
  device,
  appMode,
  isConnectedTarget,
  index = 0,
  onConnect,
  onDisconnect,
}) => {
  const isHost = device.is_host;
  const canConnectAsClient = appMode !== "host" && isHost;
  const keyShort = device.noise_public_key_b64
    ? device.noise_public_key_b64.slice(0, 10)
    : "Noise_XX";

  return (
    <motion.article
      layout
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.97 }}
      transition={{
        duration: 0.22,
        delay: Math.min(index * 0.04, 0.16),
        ease: EASE_SMOOTH,
      }}
      className="group flex flex-col overflow-hidden rounded-2xl bg-[#13151B] border border-white/[0.06] hover:border-white/[0.13] hover:bg-[#161922] transition-all duration-200"
    >
      {/* 16:10 Visual Surface */}
      <div className="relative aspect-[16/10] w-full overflow-hidden bg-[#0E1016]">
        <div
          className={`h-full w-full flex items-center justify-center transition-transform duration-500 ease-out group-hover:scale-[1.03] ${
            isHost
              ? "bg-gradient-to-br from-[#1A2138] via-[#131724] to-[#0D0F16]"
              : "bg-gradient-to-br from-[#17262A] via-[#121720] to-[#0D0F16]"
          }`}
        >
          {isHost ? (
            <Monitor className="h-9 w-9 text-[#8CA6FF]/25" strokeWidth={1.5} />
          ) : (
            <Smartphone className="h-9 w-9 text-[#6EE7B7]/25" strokeWidth={1.5} />
          )}
        </div>

        {/* Measured Contrast Scrim */}
        <div
          aria-hidden="true"
          className="absolute inset-0 bg-gradient-to-t from-[#13151B] via-[#13151B]/20 to-black/35"
        />

        {/* Top Bar Inside Preview */}
        <div className="absolute top-3 inset-x-3 flex items-center justify-between gap-2">
          <div className="inline-flex items-center gap-1.5 rounded-lg bg-black/55 backdrop-blur-md border border-white/[0.08] px-2 py-1 text-[11px] font-medium text-[#E4E7F0]">
            {isHost ? (
              <WindowsLogoIcon className="h-3 w-3 text-[#8CA6FF]" />
            ) : (
              <Smartphone className="h-3 w-3 text-[#6EE7B7]" />
            )}
            <span className="truncate max-w-[120px]">
              {isHost ? "Windows Host" : "Thiết bị khách"}
            </span>
          </div>

          <span className="rounded-lg bg-black/55 backdrop-blur-md border border-white/[0.08] px-2 py-1 font-mono text-[10.5px] tabular-nums whitespace-nowrap text-[#6EE7B7]">
            {isConnectedTarget ? "Đang kết nối" : "Trực tuyến"}
          </span>
        </div>

        {/* Bottom Quiet Tag */}
        <div className="absolute bottom-2.5 left-3 right-3 flex items-center justify-between text-[11px] text-[#B8BFCE]">
          <span className="truncate font-mono text-[10.5px] text-[#8B90A0]">
            {device.device_id}
          </span>
          <span className="font-mono text-[10.5px] text-[#7E8496] shrink-0">
            {keyShort}…
          </span>
        </div>
      </div>

      {/* Card Body */}
      <div className="flex-1 flex flex-col justify-between p-4 gap-3.5">
        <div className="min-w-0 space-y-1">
          <h3 className="font-display text-[15px] font-semibold tracking-tight text-[#F4F6FA] truncate">
            {device.device_name || device.device_id}
          </h3>
          <p className="text-xs text-[#8B90A0] truncate">
            Mã hóa Noise_XX · P2P sẵn sàng
          </p>
        </div>

        {isHost ? (
          isConnectedTarget ? (
            <motion.button
              type="button"
              whileTap={{ scale: 0.97 }}
              onClick={onDisconnect}
              className="w-full cursor-pointer inline-flex items-center justify-center gap-1.5 rounded-xl bg-[#F87171]/15 hover:bg-[#F87171]/25 border border-[#F87171]/30 px-4 py-2.5 text-xs font-semibold text-[#FCA5A5] transition-colors whitespace-nowrap"
            >
              <PhoneOff className="h-3.5 w-3.5" />
              Ngắt kết nối
            </motion.button>
          ) : (
            <motion.button
              type="button"
              disabled={!canConnectAsClient}
              whileTap={canConnectAsClient ? { scale: 0.97 } : undefined}
              onClick={() => onConnect(device)}
              className={`w-full inline-flex items-center justify-center gap-1.5 rounded-xl px-4 py-2.5 text-xs font-semibold transition-colors whitespace-nowrap ${
                canConnectAsClient
                  ? "cursor-pointer bg-[#1D2231] hover:bg-[#6B8AFF] text-[#ECEEF2] hover:text-[#0B0C0F]"
                  : "cursor-not-allowed bg-[#181B23] text-[#5C6274]"
              }`}
              title={
                appMode === "host"
                  ? "Chuyển sang chế độ Cả hai hoặc Chỉ Client trong Cài đặt để kết nối"
                  : `Kết nối tới ${device.device_name || device.device_id}`
              }
            >
              {canConnectAsClient ? (
                <>
                  Kết nối
                  <ArrowUpRight className="h-3.5 w-3.5" />
                </>
              ) : (
                "Đang ở chế độ chỉ Host"
              )}
            </motion.button>
          )
        ) : (
          <div className="w-full text-center rounded-xl bg-[#181B23] px-3 py-2 text-xs text-[#7E8496]">
            Thiết bị điều khiển
          </div>
        )}
      </div>
    </motion.article>
  );
};
