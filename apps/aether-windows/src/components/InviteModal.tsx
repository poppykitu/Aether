import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, Copy, Plus, Trash2, X } from "lucide-react";
import {
  describePermissionBitmask,
  type InviteInfo,
  type InvitePermissionsPayload,
} from "../types/aether";
import { Switch } from "./UiPrimitives";
import { EASE_SMOOTH, modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface InviteModalProps {
  open: boolean;
  inviteCode: string | null;
  invites: InviteInfo[];
  onClose: () => void;
  onCreateInvite: (permissions: InvitePermissionsPayload) => void;
  onRevokeInvite: (inviteCode: string) => void;
}

export const InviteModal: React.FC<InviteModalProps> = ({
  open,
  inviteCode,
  invites,
  onClose,
  onCreateInvite,
  onRevokeInvite,
}) => {
  const [permissions, setPermissions] = useState<InvitePermissionsPayload>({
    gamepad: true,
    mic: true,
    mouse_kb: false,
    clipboard: false,
  });
  const [copiedCode, setCopiedCode] = useState<string | null>(null);

  const handleCopy = (code: string) => {
    navigator.clipboard?.writeText(code).catch(() => {});
    setCopiedCode(code);
    window.setTimeout(() => setCopiedCode(null), 1600);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="invite-modal-backdrop"
          variants={modalBackdropVariants}
          initial="hidden"
          animate="visible"
          exit="exit"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="invite-modal-title"
          onClick={onClose}
        >
          <motion.div
            variants={modalPanelVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="w-full max-w-[520px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
              <div>
                <h2 id="invite-modal-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                  Mời bạn bè
                </h2>
                <p className="mt-0.5 text-xs text-[#8B90A0]">
                  Tạo mã mời tạm thời và chọn quyền điều khiển cụ thể cho khách
                </p>
              </div>
              <button
                type="button"
                onClick={onClose}
                className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
                aria-label="Đóng"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            {/* Permission selector */}
            <div className="px-6 py-5 space-y-3.5">
              <div className="text-xs font-medium text-[#9BA3B8]">
                Quyền cho mã mời mới
              </div>

              <div className="space-y-3">
                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-sm text-[#ECEEF2]">Tay cầm Xbox 360 ảo</div>
                    <div className="text-xs text-[#7E8496]">
                      Hỗ trợ chơi chung kèm phản hồi rung
                    </div>
                  </div>
                  <Switch
                    checked={permissions.gamepad}
                    onChange={(v) => setPermissions((p) => ({ ...p, gamepad: v }))}
                    ariaLabel="Cho phép Tay cầm"
                  />
                </div>

                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-sm text-[#ECEEF2]">Micro 2 chiều</div>
                    <div className="text-xs text-[#7E8496]">
                      Nhận giọng nói từ thiết bị khách vào máy Host
                    </div>
                  </div>
                  <Switch
                    checked={permissions.mic}
                    onChange={(v) => setPermissions((p) => ({ ...p, mic: v }))}
                    ariaLabel="Cho phép Micro"
                  />
                </div>

                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-sm text-[#ECEEF2]">Chuột & Bàn phím</div>
                    <div className="text-xs text-[#7E8496]">
                      Cho phép điều khiển con trỏ và gõ phím trực tiếp
                    </div>
                  </div>
                  <Switch
                    checked={permissions.mouse_kb}
                    onChange={(v) => setPermissions((p) => ({ ...p, mouse_kb: v }))}
                    ariaLabel="Cho phép Chuột và Bàn phím"
                  />
                </div>

                <div className="flex items-center justify-between gap-4">
                  <div>
                    <div className="text-sm text-[#ECEEF2]">Đồng bộ bảng nhớ tạm</div>
                    <div className="text-xs text-[#7E8496]">
                      Chia sẻ văn bản sao chép giữa hai máy
                    </div>
                  </div>
                  <Switch
                    checked={permissions.clipboard}
                    onChange={(v) => setPermissions((p) => ({ ...p, clipboard: v }))}
                    ariaLabel="Cho phép bảng nhớ tạm"
                  />
                </div>
              </div>

              <div className="pt-2">
                <button
                  type="button"
                  onClick={() => onCreateInvite(permissions)}
                  className="cursor-pointer w-full inline-flex items-center justify-center gap-2 rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2.5 text-xs font-medium text-[#0B0C0F] transition-colors"
                >
                  <Plus className="h-4 w-4" />
                  Tạo mã mời mới
                </button>
              </div>

              {inviteCode && (
                <div className="rounded-xl bg-[#0F1117] border border-[#6B8AFF]/25 px-4 py-3 flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <div className="text-[11px] text-[#8B90A0]">Mã mời vừa tạo</div>
                    <div className="font-mono text-sm font-semibold text-[#A5B8FF] tracking-wider">
                      {inviteCode}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => handleCopy(inviteCode)}
                    className="cursor-pointer inline-flex items-center gap-1.5 rounded-lg bg-[#1D2231] hover:bg-[#272E42] px-3 py-1.5 text-xs text-[#ECEEF2]"
                  >
                    {copiedCode === inviteCode ? (
                      <>
                        <Check className="h-3.5 w-3.5 text-[#34D399]" />
                        Đã chép
                      </>
                    ) : (
                      <>
                        <Copy className="h-3.5 w-3.5" />
                        Sao chép
                      </>
                    )}
                  </button>
                </div>
              )}
            </div>

            {/* Active invite codes */}
            <div className="border-t border-white/[0.06] bg-[#101218] px-6 py-5">
              <div className="flex items-center justify-between">
                <span className="text-xs font-medium text-[#9BA3B8]">
                  Mã mời đang hoạt động ({invites.length})
                </span>
              </div>

              {invites.length === 0 ? (
                <p className="mt-3 text-xs text-[#6E7485]">
                  Chưa có mã mời nào đang mở. Chọn quyền phía trên và nhấn Tạo mã mời mới.
                </p>
              ) : (
                <div className="mt-3 divide-y divide-white/[0.06] max-h-44 overflow-y-auto">
                  <AnimatePresence initial={false}>
                    {invites.map((inv) => (
                      <motion.div
                        key={inv.invite_code}
                        layout
                        initial={{ opacity: 0, y: 6 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, height: 0 }}
                        transition={{ duration: 0.16, ease: EASE_SMOOTH }}
                        className="py-3 first:pt-1 last:pb-0 flex items-center justify-between gap-3 overflow-hidden"
                      >
                        <div className="min-w-0">
                          <div className="font-mono text-sm font-medium text-[#F4F6FA] tracking-wide">
                            {inv.invite_code}
                          </div>
                          <div className="mt-0.5 text-xs text-[#8B90A0] truncate">
                            {describePermissionBitmask(inv.permissions)}
                          </div>
                        </div>

                        <div className="flex items-center gap-1.5 shrink-0">
                          <button
                            type="button"
                            onClick={() => handleCopy(inv.invite_code)}
                            className="cursor-pointer rounded-lg px-2.5 py-1.5 text-xs text-[#C8CDD9] hover:bg-white/[0.06] transition-colors inline-flex items-center gap-1"
                          >
                            {copiedCode === inv.invite_code ? (
                              <>
                                <Check className="h-3.5 w-3.5 text-[#34D399]" />
                                Đã chép
                              </>
                            ) : (
                              <>
                                <Copy className="h-3.5 w-3.5" />
                                Chép
                              </>
                            )}
                          </button>
                          <button
                            type="button"
                            onClick={() => onRevokeInvite(inv.invite_code)}
                            className="cursor-pointer rounded-lg px-2.5 py-1.5 text-xs text-[#FCA5A5] hover:bg-[#F87171]/12 transition-colors inline-flex items-center gap-1"
                            aria-label={`Thu hồi mã ${inv.invite_code}`}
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
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
};
