import React from "react";
import { AnimatePresence, motion } from "motion/react";
import { PhoneOff, QrCode, RefreshCw, Search, UserPlus } from "lucide-react";
import type { DeviceRecord, UiStateSnapshot } from "../types/aether";
import { DeviceCard } from "./DeviceCard";
import { SegmentedControl } from "./UiPrimitives";
import { viewTransitionVariants } from "../lib/motion";

export type DeviceFilter = "all" | "hosts";

interface ClientWorkspaceProps {
  state: UiStateSnapshot;
  remoteDevices: DeviceRecord[];
  connectableHosts: DeviceRecord[];
  filteredDevices: DeviceRecord[];
  deviceFilter: DeviceFilter;
  searchQuery: string;
  refreshing: boolean;
  onFilterChange: (filter: DeviceFilter) => void;
  onSearchChange: (q: string) => void;
  onOpenConnectInvite: () => void;
  onOpenPairModal: () => void;
  onRefresh: () => void;
  onConnect: (device: DeviceRecord) => void;
  onDisconnect: () => void;
}

export const ClientWorkspace: React.FC<ClientWorkspaceProps> = ({
  state,
  remoteDevices,
  connectableHosts,
  filteredDevices,
  deviceFilter,
  searchQuery,
  refreshing,
  onFilterChange,
  onSearchChange,
  onOpenConnectInvite,
  onOpenPairModal,
  onRefresh,
  onConnect,
  onDisconnect,
}) => (
  <motion.div
    key="view-client"
    variants={viewTransitionVariants}
    initial="hidden"
    animate="visible"
    exit="exit"
    className="space-y-6"
  >
    <div className="flex flex-wrap items-center justify-between gap-4">
      <div>
        <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
          Kết nối máy tính
        </h1>
        <p className="mt-1 text-xs text-[#8B90A0]">
          {connectableHosts.length} máy Host đang trực tuyến và sẵn sàng truyền phát
        </p>
      </div>

      <div className="flex flex-wrap items-center gap-2 shrink-0">
        <button
          type="button"
          onClick={onOpenConnectInvite}
          className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
        >
          <UserPlus className="h-3.5 w-3.5 text-[#8B90A0]" />
          Nhập mã mời
        </button>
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
          onClick={onRefresh}
          className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#151821] hover:bg-[#1C202B] border border-white/[0.07] px-3.5 py-2 text-xs font-medium text-[#D8DCE6] transition-colors whitespace-nowrap"
          aria-label="Làm mới danh sách máy tính"
        >
          <RefreshCw className={`h-3.5 w-3.5 text-[#8B90A0] ${refreshing ? "animate-spin" : ""}`} />
          Làm mới
        </button>
      </div>
    </div>

    {state.client_session && (
      <div className="rounded-2xl bg-[#161B2B] border border-[#6B8AFF]/30 px-5 py-3.5 flex flex-wrap items-center justify-between gap-3">
        <div className="text-xs">
          <span className="text-[#8B90A0]">Đang điều khiển máy tính: </span>
          <span className="font-semibold text-[#F4F6FA]">
            {state.client_session.target_device_name}
          </span>
        </div>
        <button
          type="button"
          onClick={onDisconnect}
          className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#F87171]/15 hover:bg-[#F87171]/25 border border-[#F87171]/30 px-3.5 py-1.5 text-xs font-medium text-[#FCA5A5]"
        >
          <PhoneOff className="h-3.5 w-3.5" />
          Ngắt kết nối
        </button>
      </div>
    )}

    <div className="flex flex-wrap items-center justify-between gap-3">
      <SegmentedControl<DeviceFilter>
        ariaLabel="Lọc danh sách máy tính"
        value={deviceFilter}
        onChange={onFilterChange}
        options={[
          { value: "all", label: `Tất cả (${remoteDevices.length})` },
          { value: "hosts", label: `Máy Host (${connectableHosts.length})` },
        ]}
      />

      <div className="relative w-full sm:w-64">
        <Search className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-[#6E7485]" />
        <input
          type="text"
          value={searchQuery}
          onChange={(e) => onSearchChange(e.target.value)}
          placeholder="Tìm theo tên hoặc mã máy…"
          aria-label="Tìm kiếm máy tính"
          className="w-full rounded-xl bg-[#13151B] border border-white/[0.06] focus:border-[#6B8AFF]/70 pl-9 pr-3 py-2 text-xs text-[#ECEEF2] placeholder:text-[#6E7485] focus:outline-none transition-colors"
        />
      </div>
    </div>

    {refreshing ? (
      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
        {[1, 2, 3].map((n) => (
          <div
            key={n}
            className="h-[268px] rounded-2xl bg-[#13151B] border border-white/[0.05] animate-pulse"
          />
        ))}
      </div>
    ) : filteredDevices.length === 0 ? (
      <div className="rounded-2xl bg-[#13151B] border border-white/[0.06] px-6 py-12 text-center space-y-2.5">
        <p className="text-sm text-[#AEB4C4]">Chưa thấy máy tính nào đang trực tuyến</p>
        <p className="text-xs text-[#7E8496] max-w-sm mx-auto">
          Đăng nhập cùng tài khoản Google trên Windows Host, hoặc dùng nút Nhập mã mời để kết nối tới máy bạn bè.
        </p>
        <div className="pt-2 flex items-center justify-center gap-2">
          <button
            type="button"
            onClick={onRefresh}
            className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#1C202B] hover:bg-[#252A38] border border-white/[0.08] px-4 py-2 text-xs font-medium text-[#ECEEF2]"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            Làm mới
          </button>
        </div>
      </div>
    ) : (
      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
        <AnimatePresence initial={false}>
          {filteredDevices.map((device, index) => (
            <DeviceCard
              key={device.device_id}
              device={device}
              index={index}
              appMode={state.device_mode}
              isConnectedTarget={state.client_session?.target_device_id === device.device_id}
              onConnect={onConnect}
              onDisconnect={onDisconnect}
            />
          ))}
        </AnimatePresence>
      </div>
    )}
  </motion.div>
);
