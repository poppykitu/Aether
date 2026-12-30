import React from "react";
import { Minus, Square, X } from "lucide-react";
import { BrandMark } from "./UiPrimitives";
import { isMacOS } from "../lib/platform";

interface TitleBarProps {
  minimizeToTray: boolean;
  onMinimize: () => void;
  onToggleMaximize: () => void;
  onClose: () => void;
}

export const TitleBar: React.FC<TitleBarProps> = ({
  minimizeToTray,
  onMinimize,
  onToggleMaximize,
  onClose,
}) => (
  <header
    data-tauri-drag-region
    className={`h-10 shrink-0 bg-[#0E1015]/95 backdrop-blur-md border-b border-white/[0.06] flex items-center justify-between select-none ${
      isMacOS ? "pl-[78px] pr-4" : "px-4"
    }`}
  >
    <div data-tauri-drag-region className="flex items-center gap-2.5">
      <BrandMark size={18} />
      <span
        data-tauri-drag-region
        className="font-display text-xs font-semibold tracking-tight text-[#D8DCE6] whitespace-nowrap"
      >
        Aether
      </span>
      {isMacOS && (
        <span
          data-tauri-drag-region
          className="rounded-md bg-white/[0.05] border border-white/[0.08] px-1.5 py-0.5 text-[10px] font-medium text-[#8B90A0]"
        >
          macOS
        </span>
      )}
    </div>

    {!isMacOS && (
      <div className="flex items-center gap-1">
        <button
          type="button"
          onClick={onMinimize}
          className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
          aria-label="Thu nhỏ cửa sổ"
        >
          <Minus className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={onToggleMaximize}
          className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
          aria-label="Phóng to cửa sổ"
        >
          <Square className="h-3 w-3" />
        </button>
        <button
          type="button"
          onClick={onClose}
          className="cursor-pointer flex h-7 w-9 items-center justify-center rounded-lg text-[#7E8496] hover:bg-[#F87171]/18 hover:text-[#FCA5A5] transition-colors"
          aria-label={minimizeToTray ? "Thu gọn xuống khay hệ thống" : "Đóng ứng dụng"}
          title={minimizeToTray ? "Thu gọn xuống khay hệ thống" : "Đóng ứng dụng"}
        >
          <X className="h-3.5 w-3.5" />
        </button>
      </div>
    )}
  </header>
);
