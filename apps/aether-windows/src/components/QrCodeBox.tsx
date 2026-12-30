import React, { useEffect, useState } from "react";
import QRCode from "qrcode";
import { Loader2, RefreshCw } from "lucide-react";

interface QrCodeBoxProps {
  payload: string | null;
  expiresAtUnix: number | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
  size?: number;
}

export const QrCodeBox: React.FC<QrCodeBoxProps> = ({
  payload,
  expiresAtUnix,
  loading,
  error,
  onRefresh,
  size = 180,
}) => {
  const [svgMarkup, setSvgMarkup] = useState<string>("");
  const [nowSec, setNowSec] = useState<number>(() => Math.floor(Date.now() / 1000));

  useEffect(() => {
    const id = window.setInterval(() => {
      setNowSec(Math.floor(Date.now() / 1000));
    }, 1000);
    return () => window.clearInterval(id);
  }, []);

  useEffect(() => {
    let active = true;
    if (!payload) {
      setSvgMarkup("");
      return;
    }
    QRCode.toString(payload, {
      type: "svg",
      margin: 1,
      errorCorrectionLevel: "M",
      color: { dark: "#0B0C0F", light: "#FFFFFF" },
    })
      .then((svg) => {
        if (active) setSvgMarkup(svg);
      })
      .catch(() => {
        if (active) setSvgMarkup("");
      });
    return () => {
      active = false;
    };
  }, [payload]);

  const remaining = expiresAtUnix ? Math.max(0, expiresAtUnix - nowSec) : 0;
  const expired = Boolean(payload && expiresAtUnix && remaining === 0);
  const mins = Math.floor(remaining / 60);
  const secs = remaining % 60;

  return (
    <div className="flex flex-col items-center">
      <div
        className={`relative overflow-hidden rounded-2xl p-2.5 shadow-lg border border-white/10 ${
          svgMarkup && !loading && !expired && !error ? "bg-white" : "bg-[#14161D]"
        }`}
        style={{ width: size, height: size }}
      >
        {svgMarkup ? (
          <div
            className={`h-full w-full transition-opacity duration-200 [&>svg]:h-full [&>svg]:w-full ${
              loading || expired || error ? "opacity-20" : "opacity-100"
            }`}
            dangerouslySetInnerHTML={{ __html: svgMarkup }}
            aria-label="Mã QR Aether"
          />
        ) : (
          <div className="h-full w-full rounded-xl bg-[#14161D]" />
        )}

        {(loading || expired || error || !payload) && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2.5 rounded-2xl bg-[#0E1015]/85 backdrop-blur-xs p-3 text-center">
            {loading ? (
              <>
                <Loader2 className="h-6 w-6 animate-spin text-[#6B8AFF]" />
                <span className="text-xs font-medium text-[#ECEEF2]">
                  Đang tạo mã QR…
                </span>
              </>
            ) : (
              <>
                <span className="text-xs font-medium text-[#F4F6FA]">
                  {error
                    ? "Không tạo được mã QR"
                    : expired
                    ? "Mã QR đã hết hạn"
                    : "Chưa có mã QR"}
                </span>
                <button
                  type="button"
                  onClick={onRefresh}
                  className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-[#6B8AFF] hover:bg-[#7A96FF] px-3.5 py-2 text-xs font-medium text-[#0B0C0F] transition-colors"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  Tạo mã mới
                </button>
              </>
            )}
          </div>
        )}
      </div>

      {payload && !loading && !expired && !error && (
        <div className="mt-4 flex items-center gap-2.5 text-xs text-[#7E8496]">
          <span className="font-mono tabular-nums">
            Hiệu lực {mins}:{String(secs).padStart(2, "0")}
          </span>
          <span aria-hidden="true">·</span>
          <button
            type="button"
            onClick={onRefresh}
            className="cursor-pointer text-[#A5B8FF] hover:text-white transition-colors"
          >
            Làm mới mã
          </button>
        </div>
      )}
    </div>
  );
};
