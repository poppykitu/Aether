import React from "react";
import { motion } from "motion/react";
import { LogOut, Monitor, Server, SlidersHorizontal, Users } from "lucide-react";
import type { NavSection, UiStateSnapshot } from "../types/aether";
import { SPRING_SNAPPY } from "../lib/motion";

interface AppSidebarProps {
  activeNav: NavSection;
  onSelectNav: (nav: NavSection) => void;
  state: UiStateSnapshot;
  hostCount: number;
  userDisplayName: string;
  userSubLabel: string;
  initials: string;
  onSignOut: () => void;
}

export const AppSidebar: React.FC<AppSidebarProps> = ({
  activeNav,
  onSelectNav,
  state,
  hostCount,
  userDisplayName,
  userSubLabel,
  initials,
  onSignOut,
}) => {
  const navItems: Array<{
    id: NavSection;
    label: string;
    icon: React.ReactNode;
    trailing?: React.ReactNode;
  }> = [
    {
      id: "client",
      label: "Kết nối",
      icon: <Monitor className="h-4 w-4" strokeWidth={1.8} />,
      trailing: (
        <span className="relative z-10 font-mono text-[11px] text-[#6E7485] tabular-nums">
          {hostCount}
        </span>
      ),
    },
    {
      id: "host",
      label: "Quản lý Host",
      icon: <Server className="h-4 w-4" strokeWidth={1.8} />,
      trailing: (
        <span
          className={`relative z-10 h-2 w-2 rounded-full transition-colors ${
            state.active_session
              ? "bg-[#6B8AFF]"
              : state.host_running && state.device_mode !== "client"
              ? "bg-[#34D399]"
              : "bg-[#4B5163]"
          }`}
        />
      ),
    },
    {
      id: "invites",
      label: "Mời bạn bè",
      icon: <Users className="h-4 w-4" strokeWidth={1.8} />,
      trailing:
        state.invites.length > 0 ? (
          <span className="relative z-10 font-mono text-[11px] text-[#6E7485] tabular-nums">
            {state.invites.length}
          </span>
        ) : undefined,
    },
    {
      id: "settings",
      label: "Cài đặt",
      icon: <SlidersHorizontal className="h-4 w-4" strokeWidth={1.8} />,
    },
  ];

  return (
    <aside className="w-[236px] shrink-0 bg-[#101217]/95 backdrop-blur-xl border-r border-white/[0.06] flex flex-col justify-between p-3.5">
      <nav className="space-y-1" aria-label="Điều hướng chính">
        {navItems.map((item) => {
          const active = activeNav === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectNav(item.id)}
              className={`relative cursor-pointer w-full flex items-center justify-between rounded-xl px-3.5 py-2.5 text-[13.5px] font-medium transition-colors whitespace-nowrap ${
                active
                  ? "text-[#F4F6FA]"
                  : "text-[#8B90A0] hover:bg-white/[0.03] hover:text-[#D8DCE6]"
              }`}
            >
              {active && (
                <motion.span
                  layoutId="sidebar-active-pill"
                  transition={SPRING_SNAPPY}
                  className="absolute inset-0 rounded-xl bg-[#1A1D26] border border-white/[0.05]"
                  aria-hidden="true"
                />
              )}
              <span className="relative z-10 flex items-center gap-3">
                {item.icon}
                {item.label}
              </span>
              {item.trailing}
            </button>
          );
        })}
      </nav>

      <div className="pt-2.5 border-t border-white/[0.06]">
        <div className="flex items-center justify-between gap-2 px-2 py-1.5">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="h-8 w-8 rounded-full bg-[#1E222E] border border-white/[0.08] flex items-center justify-center text-xs font-semibold text-[#ECEEF2] shrink-0">
              {initials}
            </div>
            <div className="min-w-0">
              <div className="text-xs font-medium text-[#ECEEF2] truncate">
                {userDisplayName}
              </div>
              <div className="text-[11px] text-[#7E8496] truncate">
                {userSubLabel}
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={onSignOut}
            className="cursor-pointer rounded-lg p-1.5 text-[#7E8496] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors shrink-0"
            aria-label="Đăng xuất"
            title="Đăng xuất"
          >
            <LogOut className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </aside>
  );
};
