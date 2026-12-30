import React from "react";
import { Cpu, Keyboard, Monitor, Volume2, Zap } from "lucide-react";

const SHORTCUTS = [
  { key: "F8", desc: "Khóa / mở khóa chuột tương đối (FPS)" },
  { key: "F11", desc: "Chuyển chế độ toàn màn hình" },
  { key: "Ctrl + Opt + Shift + Q", desc: "Đóng nhanh cửa sổ stream" },
];

const CAPABILITIES = [
  { icon: Zap, label: "Giải mã VideoToolbox", detail: "H.264 & HEVC tăng tốc phần cứng" },
  { icon: Monitor, label: "Render Metal zero-copy", detail: "NV12 BT.709 · giữ nguyên tỉ lệ" },
  { icon: Volume2, label: "CoreAudio AudioQueue", detail: "Âm thanh stereo 48 kHz độ trễ thấp" },
  { icon: Cpu, label: "LaunchAgent tự khởi động", detail: "Tích hợp chuẩn macOS User Agent" },
];

export const MacCapabilitiesCard: React.FC = () => (
  <div className="p-6 space-y-5">
    <div className="flex flex-wrap items-center justify-between gap-3">
      <div>
        <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
          <span>Aether Native trên macOS</span>
          <span className="inline-flex items-center rounded-full bg-emerald-500/15 px-2.5 py-0.5 text-[11px] font-medium text-emerald-300 border border-emerald-500/25">
            Client sẵn sàng
          </span>
        </div>
        <p className="mt-1 text-xs text-[#8B90A0] leading-relaxed max-w-xl">
          Tối ưu cho Apple Silicon (Metal + VideoToolbox). Chế độ Host nhận kết nối hiện chỉ khả dụng trên Windows — bạn có thể kết nối và điều khiển mọi Windows Host từ máy Mac này.
        </p>
      </div>
    </div>

    <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
      {CAPABILITIES.map(({ icon: Icon, label, detail }) => (
        <div
          key={label}
          className="rounded-xl bg-[#0F1117] border border-white/[0.06] px-4 py-3 flex items-start gap-3"
        >
          <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#1A1E2A] text-[#8CA6FF]">
            <Icon className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="text-xs font-medium text-[#ECEEF2]">{label}</div>
            <div className="mt-0.5 text-[11px] text-[#7E8496]">{detail}</div>
          </div>
        </div>
      ))}
    </div>

    <div className="rounded-xl bg-[#0F1117] border border-white/[0.06] px-4 py-3.5 space-y-2">
      <div className="flex items-center gap-2 text-xs font-medium text-[#ECEEF2]">
        <Keyboard className="h-3.5 w-3.5 text-[#8CA6FF]" />
        <span>Phím tắt trong cửa sổ stream</span>
      </div>
      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 pt-1">
        {SHORTCUTS.map((s) => (
          <div key={s.key} className="text-[11px] text-[#8B90A0] space-y-1">
            <kbd className="inline-block rounded-md bg-white/[0.07] border border-white/[0.1] px-2 py-0.5 font-mono text-[10.5px] text-[#ECEEF2]">
              {s.key}
            </kbd>
            <div className="leading-snug">{s.desc}</div>
          </div>
        ))}
      </div>
    </div>
  </div>
);
