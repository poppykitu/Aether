import React, { useState } from "react";
import { AnimatePresence, motion } from "motion/react";
import { Check, ExternalLink, Loader2, Server, Terminal, X } from "lucide-react";
import type { UiStateSnapshot } from "../types/aether";
import { BrandMark, Switch } from "../components/UiPrimitives";
import { QrCodeBox } from "../components/QrCodeBox";
import { EASE_SMOOTH, modalBackdropVariants, modalPanelVariants } from "../lib/motion";

interface AuthScreenProps {
  state: UiStateSnapshot;
  busyAction: "google" | "dev" | null;
  errorMessage: string | null;
  onRefreshLoginQr: () => void;
  onGoogleLogin: () => void;
  onCancelGoogleLogin: () => void;
  onDevLogin: () => void;
  onOpenServerConfig: (signalUrl: string, stunUrl: string) => Promise<void>;
}

export const AuthScreen: React.FC<AuthScreenProps> = ({
  state,
  busyAction,
  errorMessage,
  onRefreshLoginQr,
  onGoogleLogin,
  onCancelGoogleLogin,
  onDevLogin,
  onOpenServerConfig,
}) => {
  const [rememberSession, setRememberSession] = useState(true);
  const [acceptedTerms, setAcceptedTerms] = useState(true);
  const [termsError, setTermsError] = useState(false);
  const [termsModalOpen, setTermsModalOpen] = useState(false);
  const [serverModalOpen, setServerModalOpen] = useState(false);
  const [signalDraft, setSignalDraft] = useState(state.signal_url);
  const [stunDraft, setStunDraft] = useState(state.stun_url);

  const handleGoogleClick = () => {
    if (!acceptedTerms) {
      setTermsError(true);
      return;
    }
    setTermsError(false);
    onGoogleLogin();
  };

  const handleDevClick = () => {
    if (!acceptedTerms) {
      setTermsError(true);
      return;
    }
    setTermsError(false);
    onDevLogin();
  };

  const displayError = errorMessage || state.last_error;

  return (
    <div className="flex-1 flex items-center justify-center px-6 py-8 overflow-y-auto">
      <motion.div
        initial={{ opacity: 0, y: 12, scale: 0.985 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.24, ease: EASE_SMOOTH }}
        className="w-full max-w-[820px] rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden grid grid-cols-1 md:grid-cols-2"
      >
        {/* Left: Google OAuth PKCE */}
        <div className="p-8 md:p-10 flex flex-col justify-between border-b md:border-b-0 md:border-r border-white/[0.06]">
          <div>
            <div className="flex items-center gap-2.5">
              <BrandMark size={28} />
              <span className="font-display text-lg font-semibold tracking-tight text-[#F4F6FA]">
                Aether
              </span>
            </div>

            <h1 className="mt-7 text-2xl font-semibold tracking-tight text-[#F4F6FA] leading-snug">
              Điều khiển máy tính từ xa, gọn nhẹ và bảo mật
            </h1>
            <p className="mt-3 text-sm leading-relaxed text-[#8B90A0]">
              Đăng nhập để truy cập nhanh máy tính của bạn từ bất cứ đâu, kết nối dễ dàng với điện thoại và luôn giữ an toàn cho mọi phiên điều khiển.
            </p>
          </div>

          <div className="mt-8 space-y-4">
            {displayError && (
              <div className="rounded-xl bg-[#F87171]/12 border border-[#F87171]/25 px-3.5 py-2.5 text-xs text-[#FCA5A5] leading-relaxed">
                {displayError}
              </div>
            )}

            {state.oauth_pending ? (
              <div className="space-y-2">
                <div className="w-full flex items-center justify-center gap-2.5 rounded-xl bg-[#1B1E28] border border-white/[0.08] px-4 py-3 text-xs font-medium text-[#ECEEF2]">
                  <Loader2 className="h-4 w-4 animate-spin text-[#6B8AFF]" />
                  <span>Đang chờ xác nhận từ trình duyệt…</span>
                </div>
                <button
                  type="button"
                  onClick={onCancelGoogleLogin}
                  className="cursor-pointer w-full rounded-xl py-2 text-xs text-[#8B90A0] hover:text-[#ECEEF2] transition-colors"
                >
                  Hủy phiên đăng nhập Google
                </button>
              </div>
            ) : (
              <button
                type="button"
                onClick={handleGoogleClick}
                disabled={busyAction !== null}
                className="cursor-pointer w-full flex items-center justify-center gap-2.5 rounded-xl bg-[#F4F6FA] hover:bg-white disabled:opacity-70 px-4 py-3 text-sm font-medium text-[#101218] transition-colors"
              >
                {busyAction === "google" ? (
                  <>
                    <Loader2 className="h-4 w-4 animate-spin text-[#101218]" />
                    <span>Đang mở trình duyệt…</span>
                  </>
                ) : (
                  <>
                    <svg className="h-4 w-4" viewBox="0 0 24 24" aria-hidden="true">
                      <path
                        fill="#4285F4"
                        d="M23.49 12.27c0-.79-.07-1.54-.19-2.27H12v4.51h6.47c-.29 1.48-1.14 2.73-2.4 3.58v3h3.86c2.26-2.09 3.56-5.17 3.56-8.82z"
                      />
                      <path
                        fill="#34A853"
                        d="M12 24c3.24 0 5.95-1.08 7.93-2.91l-3.86-3c-1.08.72-2.45 1.16-4.07 1.16-3.13 0-5.78-2.11-6.73-4.96H1.29v3.09C3.26 21.3 7.31 24 12 24z"
                      />
                      <path
                        fill="#FBBC05"
                        d="M5.27 14.29c-.25-.72-.38-1.49-.38-2.29s.14-1.57.38-2.29V6.62H1.29C.47 8.24 0 10.06 0 12s.47 3.76 1.29 5.38l3.98-3.09z"
                      />
                      <path
                        fill="#EA4335"
                        d="M12 4.75c1.77 0 3.35.61 4.6 1.8l3.42-3.42C17.95 1.19 15.24 0 12 0 7.31 0 3.26 2.7 1.29 6.62l3.98 3.09c.95-2.85 3.6-4.96 6.73-4.96z"
                      />
                    </svg>
                    <span>Đăng nhập với Google</span>
                    <ExternalLink className="h-3.5 w-3.5 text-[#626878]" />
                  </>
                )}
              </button>
            )}

            <div className="space-y-3 pt-1">
              <div className="flex items-center justify-between gap-3">
                <span className="text-xs text-[#8B90A0]">Ghi nhớ đăng nhập</span>
                <Switch
                  checked={rememberSession}
                  onChange={setRememberSession}
                  ariaLabel="Ghi nhớ đăng nhập"
                />
              </div>

              <div className="pt-2.5 border-t border-white/[0.06]">
                <div className="flex items-start gap-2.5">
                  <button
                    type="button"
                    role="checkbox"
                    aria-checked={acceptedTerms}
                    aria-label="Chấp nhận điều khoản sử dụng"
                    onClick={() => {
                      const next = !acceptedTerms;
                      setAcceptedTerms(next);
                      if (next) setTermsError(false);
                    }}
                    className={`mt-0.5 flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded-md border transition-colors ${
                      acceptedTerms
                        ? "bg-[#6B8AFF] border-[#6B8AFF] text-[#0B0C0F]"
                        : termsError
                        ? "bg-[#1A1D26] border-[#F87171]"
                        : "bg-[#1A1D26] border-white/[0.18] hover:border-white/[0.32]"
                    }`}
                  >
                    {acceptedTerms && <Check className="h-3 w-3" strokeWidth={2.75} />}
                  </button>
                  <span className="text-xs leading-relaxed text-[#8B90A0]">
                    Tôi đồng ý với{" "}
                    <button
                      type="button"
                      onClick={() => setTermsModalOpen(true)}
                      className="cursor-pointer text-[#C8CDD9] underline underline-offset-2 hover:text-white transition-colors"
                    >
                      Điều khoản sử dụng
                    </button>{" "}
                    và{" "}
                    <button
                      type="button"
                      onClick={() => setTermsModalOpen(true)}
                      className="cursor-pointer text-[#C8CDD9] underline underline-offset-2 hover:text-white transition-colors"
                    >
                      Chính sách bảo mật
                    </button>
                  </span>
                </div>

                <AnimatePresence>
                  {termsError && (
                    <motion.p
                      initial={{ opacity: 0, y: -4 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.16, ease: EASE_SMOOTH }}
                      className="mt-2 text-[11px] text-[#FCA5A5]"
                    >
                      Vui lòng chấp nhận điều khoản sử dụng trước khi đăng nhập.
                    </motion.p>
                  )}
                </AnimatePresence>
              </div>

              <div className="pt-2 flex items-center justify-between gap-2 text-[11.5px] text-[#7E8496]">
                <button
                  type="button"
                  onClick={handleDevClick}
                  disabled={busyAction !== null}
                  className="cursor-pointer inline-flex items-center gap-1.5 hover:text-[#D8DCE6] transition-colors"
                >
                  <Terminal className="h-3.5 w-3.5" />
                  {busyAction === "dev" ? "Đang vào Dev…" : "Đăng nhập Dev nhanh"}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setSignalDraft(state.signal_url);
                    setStunDraft(state.stun_url);
                    setServerModalOpen(true);
                  }}
                  className="cursor-pointer inline-flex items-center gap-1.5 hover:text-[#D8DCE6] transition-colors"
                >
                  <Server className="h-3.5 w-3.5" />
                  Cài đặt máy chủ
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* Right: QR Login */}
        <div className="p-8 md:p-10 bg-[#101218] flex flex-col items-center justify-center text-center">
          <div className="text-sm font-medium text-[#ECEEF2]">
            Đăng nhập bằng mã QR
          </div>
          <p className="mt-1.5 text-xs text-[#8B90A0] max-w-[260px] leading-relaxed">
            Mở Aether trên điện thoại đã đăng nhập và quét mã này để vào nhanh không cần nhập mật khẩu.
          </p>

          <div className="mt-6">
            <QrCodeBox
              payload={state.login_qr?.qr_payload ?? null}
              expiresAtUnix={state.login_qr?.expires_at_unix ?? null}
              loading={state.login_qr_loading}
              error={state.login_qr_error}
              onRefresh={onRefreshLoginQr}
              size={184}
            />
          </div>

          {state.login_qr_error && (
            <p className="mt-3 max-w-[260px] text-[11px] leading-relaxed text-[#FCA5A5]">
              {state.login_qr_error}
            </p>
          )}
        </div>
      </motion.div>

      {/* Terms Modal */}
      <AnimatePresence>
        {termsModalOpen && (
          <motion.div
            key="terms-backdrop"
            variants={modalBackdropVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
            role="dialog"
            aria-modal="true"
            aria-labelledby="terms-modal-title"
            onClick={() => setTermsModalOpen(false)}
          >
            <motion.div
              variants={modalPanelVariants}
              initial="hidden"
              animate="visible"
              exit="exit"
              className="w-full max-w-[460px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
                <h2 id="terms-modal-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                  Điều khoản & Quyền riêng tư
                </h2>
                <button
                  type="button"
                  onClick={() => setTermsModalOpen(false)}
                  className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
                  aria-label="Đóng"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>

              <div className="px-6 py-5 space-y-3 text-xs leading-relaxed text-[#9BA3B8]">
                <p>
                  <span className="font-medium text-[#ECEEF2]">1. Quyền truy cập máy tính:</span>{" "}
                  Aether chỉ kết nối tới những thiết bị thuộc tài khoản của bạn hoặc các thiết bị khách đã được bạn trực tiếp đồng ý.
                </p>
                <p>
                  <span className="font-medium text-[#ECEEF2]">2. Riêng tư dữ liệu:</span>{" "}
                  Hình ảnh màn hình, âm thanh và thao tác chuột phím được truyền trực tiếp giữa các thiết bị qua kênh mã hóa Noise_XX, không lưu trữ trên máy chủ.
                </p>
                <p>
                  <span className="font-medium text-[#ECEEF2]">3. Trách nhiệm sử dụng:</span>{" "}
                  Bạn có thể ngắt kết nối hoặc thu hồi mã mời bạn bè bất kỳ lúc nào ngay trên ứng dụng.
                </p>
              </div>

              <div className="px-6 py-4 border-t border-white/[0.06] flex items-center justify-end gap-2.5">
                <button
                  type="button"
                  onClick={() => setTermsModalOpen(false)}
                  className="cursor-pointer rounded-xl px-3.5 py-2 text-xs text-[#8B90A0] hover:text-[#ECEEF2] transition-colors"
                >
                  Đóng
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setAcceptedTerms(true);
                    setTermsError(false);
                    setTermsModalOpen(false);
                  }}
                  className="cursor-pointer rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2 text-xs font-medium text-[#0B0C0F] transition-colors"
                >
                  Tôi đồng ý
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* Server Config Modal (pre-login) */}
      <AnimatePresence>
        {serverModalOpen && (
          <motion.div
            key="server-backdrop"
            variants={modalBackdropVariants}
            initial="hidden"
            animate="visible"
            exit="exit"
            className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 backdrop-blur-sm p-4"
            role="dialog"
            aria-modal="true"
            aria-labelledby="server-modal-title"
            onClick={() => setServerModalOpen(false)}
          >
            <motion.div
              variants={modalPanelVariants}
              initial="hidden"
              animate="visible"
              exit="exit"
              className="w-full max-w-[460px] rounded-2xl bg-[#14161D] border border-white/[0.08] overflow-hidden shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            >
              <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.06]">
                <h2 id="server-modal-title" className="text-[15px] font-semibold text-[#F4F6FA]">
                  Cài đặt máy chủ kết nối
                </h2>
                <button
                  type="button"
                  onClick={() => setServerModalOpen(false)}
                  className="cursor-pointer rounded-lg p-1.5 text-[#8B90A0] hover:bg-white/[0.06] hover:text-[#ECEEF2] transition-colors"
                  aria-label="Đóng"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
              <div className="px-6 py-5 space-y-4">
                <div>
                  <label htmlFor="auth-signal-url" className="block text-xs text-[#8B90A0] mb-1.5">
                    Signaling URL
                  </label>
                  <input
                    id="auth-signal-url"
                    type="text"
                    value={signalDraft}
                    onChange={(e) => setSignalDraft(e.target.value)}
                    className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs text-[#F4F6FA] focus:outline-none"
                  />
                </div>
                <div>
                  <label htmlFor="auth-stun-url" className="block text-xs text-[#8B90A0] mb-1.5">
                    STUN Server
                  </label>
                  <input
                    id="auth-stun-url"
                    type="text"
                    value={stunDraft}
                    onChange={(e) => setStunDraft(e.target.value)}
                    className="w-full rounded-xl bg-[#0F1116] border border-white/[0.08] focus:border-[#6B8AFF] px-3.5 py-2.5 font-mono text-xs text-[#F4F6FA] focus:outline-none"
                  />
                </div>
              </div>
              <div className="px-6 py-4 border-t border-white/[0.06] flex items-center justify-end gap-2.5">
                <button
                  type="button"
                  onClick={() => setServerModalOpen(false)}
                  className="cursor-pointer rounded-xl px-3.5 py-2 text-xs text-[#8B90A0] hover:text-[#ECEEF2]"
                >
                  Hủy
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    await onOpenServerConfig(signalDraft, stunDraft);
                    setServerModalOpen(false);
                  }}
                  className="cursor-pointer rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-4 py-2 text-xs font-medium text-[#0B0C0F]"
                >
                  Lưu & Tạo lại QR
                </button>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
