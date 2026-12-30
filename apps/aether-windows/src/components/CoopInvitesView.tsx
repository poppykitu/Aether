import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, Plus, Trash2 } from "lucide-react";
import { describePermissionBitmask, type InviteInfo } from "../types/aether";
import { EASE_SMOOTH } from "../lib/motion";

interface CoopInvitesViewProps {
  invites: InviteInfo[];
  onOpenInviteModal: () => void;
  onRevokeInvite: (inviteCode: string) => void;
}

export const CoopInvitesView: React.FC<CoopInvitesViewProps> = ({
  invites,
  onOpenInviteModal,
  onRevokeInvite,
}) => {
  const [copiedCode, setCopiedCode] = useState<string | null>(null);

  const handleCopy = (code: string) => {
    navigator.clipboard?.writeText(code).catch(() => {});
    setCopiedCode(code);
    window.setTimeout(() => setCopiedCode(null), 1600);
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
            Mời bạn bè
          </h1>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Chia sẻ phiên điều khiển hoặc chơi game chung với quyền hạn tách biệt và có thể thu hồi bất kỳ lúc nào.
          </p>
        </div>

        <button
          type="button"
          onClick={onOpenInviteModal}
          className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2 text-xs font-medium text-[#0B0C0F] transition-colors whitespace-nowrap shrink-0"
        >
          <Plus className="h-3.5 w-3.5" />
          Tạo mã mời mới
        </button>
      </div>

      {/* Active Invites List */}
      <section className="rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden">
        <div className="px-6 py-4 border-b border-white/[0.06] flex items-center justify-between gap-3">
          <h2 className="text-sm font-medium text-[#F4F6FA]">
            Mã mời đang hoạt động ({invites.length})
          </h2>
          <span className="text-xs text-[#7E8496]">
            Khách vào bằng mã vẫn qua cổng duyệt 20 giây
          </span>
        </div>

        {invites.length === 0 ? (
          <div className="px-6 py-12 text-center space-y-3">
            <p className="text-sm text-[#AEB4C4]">
              Chưa có mã mời nào đang mở
            </p>
            <p className="text-xs text-[#7E8496] max-w-sm mx-auto">
              Tạo mã mời để bạn bè tham gia bằng tay cầm ảo Xbox 360, micro hoặc chuột bàn phím mà không cần chung tài khoản Google.
            </p>
            <div className="pt-2">
              <button
                type="button"
                onClick={onOpenInviteModal}
                className="cursor-pointer inline-flex items-center gap-2 rounded-xl bg-[#1C1F28] hover:bg-[#242834] border border-white/[0.08] px-4 py-2 text-xs font-medium text-[#ECEEF2] transition-colors"
              >
                <Plus className="h-3.5 w-3.5" />
                Tạo mã mời đầu tiên
              </button>
            </div>
          </div>
        ) : (
          <div className="divide-y divide-white/[0.06]">
            <AnimatePresence initial={false}>
              {invites.map((inv) => (
                <motion.div
                  key={inv.invite_code}
                  layout
                  initial={{ opacity: 0, y: 8 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, height: 0 }}
                  transition={{ duration: 0.18, ease: EASE_SMOOTH }}
                  className="px-6 py-4 flex flex-wrap items-center justify-between gap-4 overflow-hidden"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-3">
                      <span className="font-mono text-base font-medium text-[#F4F6FA] tracking-wider">
                        {inv.invite_code}
                      </span>
                      <span className="text-xs text-[#7E8496] font-mono">
                        {inv.host_device_id}
                      </span>
                    </div>
                    <div className="mt-1 text-xs text-[#8B90A0]">
                      {describePermissionBitmask(inv.permissions)}
                    </div>
                  </div>

                  <div className="flex items-center gap-2 shrink-0">
                    <button
                      type="button"
                      onClick={() => handleCopy(inv.invite_code)}
                      className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs text-[#C8CDD9] hover:bg-white/[0.06] transition-colors whitespace-nowrap shrink-0"
                    >
                      {copiedCode === inv.invite_code ? (
                        <>
                          <Check className="h-3.5 w-3.5 text-[#34D399]" />
                          Đã sao chép
                        </>
                      ) : (
                        <>
                          <Copy className="h-3.5 w-3.5" />
                          Sao chép
                        </>
                      )}
                    </button>
                    <button
                      type="button"
                      onClick={() => onRevokeInvite(inv.invite_code)}
                      className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs text-[#FCA5A5] hover:bg-[#F87171]/12 transition-colors whitespace-nowrap shrink-0"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      Thu hồi
                    </button>
                  </div>
                </motion.div>
              ))}
            </AnimatePresence>
          </div>
        )}
      </section>

      {/* Platform Security Summary */}
      <section className="rounded-2xl bg-[#13151B] border border-white/[0.06] p-6">
        <h2 className="text-sm font-medium text-[#F4F6FA]">
          Cơ chế bảo vệ & Điều khiển nền tảng
        </h2>
        <div className="mt-4 grid grid-cols-1 md:grid-cols-3 gap-6 text-xs">
          <div className="space-y-1">
            <div className="font-medium text-[#ECEEF2]">Mã hóa đầu cuối Noise_XX</div>
            <p className="text-[#8B90A0] leading-relaxed">
              Xác thực khóa công khai tĩnh và tự động tin cậy các thiết bị đăng nhập cùng tài khoản Google.
            </p>
          </div>
          <div className="space-y-1">
            <div className="font-medium text-[#ECEEF2]">Điều khiển native đa nền tảng</div>
            <p className="text-[#8B90A0] leading-relaxed">
              macOS sử dụng VideoToolbox + Metal + CoreAudio; Windows hỗ trợ VDD, tay cầm Xbox 360 ảo và cảm ứng đa điểm.
            </p>
          </div>
          <div className="space-y-1">
            <div className="font-medium text-[#ECEEF2]">Tự phục hồi P2P</div>
            <p className="text-[#8B90A0] leading-relaxed">
              Tự phục hồi khung hình khi mở UAC hoặc khóa màn hình; xuyên NAT bằng STUN và phát hiện LAN trực tiếp.
            </p>
          </div>
        </div>
      </section>
    </div>
  );
};
