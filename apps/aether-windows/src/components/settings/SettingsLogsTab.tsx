import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "motion/react";
import { Check, Copy, FolderOpen, Search, Terminal, Trash2 } from "lucide-react";
import { aetherApi } from "../../api/tauri";
import { viewTransitionVariants } from "../../lib/motion";

type LogFilter = "all" | "errors" | "client" | "network";

interface SettingsLogsTabProps {
  logs: string[];
  clientActive: boolean;
  onClearLogs: () => void;
}

function classifyLog(line: string): "error" | "warn" | "ok" | "info" {
  const lower = line.toLowerCase();
  if (
    lower.includes("error") || lower.includes("lỗi") || lower.includes("failed") ||
    lower.includes("panic") || lower.includes("rejected") || lower.includes("aborted") ||
    lower.includes("thoát với mã")
  ) {
    return "error";
  }
  if (lower.includes("warn") || lower.includes("timeout") || lower.includes("retrying")) {
    return "warn";
  }
  if (
    lower.includes("punched") || lower.includes("first video frame") ||
    lower.includes("signaling ok") || lower.includes("negotiated") || lower.includes("sẵn sàng")
  ) {
    return "ok";
  }
  return "info";
}

function matchesFilter(line: string, filter: LogFilter): boolean {
  if (filter === "all") return true;
  const lower = line.toLowerCase();
  if (filter === "errors") {
    const kind = classifyLog(line);
    return kind === "error" || kind === "warn";
  }
  if (filter === "client") {
    return lower.includes("[client]") || lower.includes("aether-client") ||
      lower.includes("video") || lower.includes("decoder") || lower.includes("fps=");
  }
  return (
    lower.includes("signaling") || lower.includes("stun") || lower.includes("nat=") ||
    lower.includes("p2p") || lower.includes("handshake") || lower.includes("connect") ||
    lower.includes("kết nối")
  );
}

export const SettingsLogsTab: React.FC<SettingsLogsTabProps> = ({
  logs,
  clientActive,
  onClearLogs,
}) => {
  const [filter, setFilter] = useState<LogFilter>("all");
  const [query, setQuery] = useState("");
  const [autoScroll, setAutoScroll] = useState(true);
  const [copied, setCopied] = useState(false);
  const [logPath, setLogPath] = useState<string | null>(null);
  const endRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    aetherApi.getLogFilePath().then(setLogPath).catch(() => {});
  }, []);

  const errorCount = useMemo(() => logs.filter((l) => classifyLog(l) === "error").length, [logs]);
  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return logs.filter((line) => matchesFilter(line, filter) && (!q || line.toLowerCase().includes(q)));
  }, [logs, filter, query]);

  useEffect(() => {
    if (autoScroll) endRef.current?.scrollIntoView({ behavior: "smooth" });
  }, [filtered.length, autoScroll]);

  const handleCopy = () => {
    navigator.clipboard?.writeText(filtered.join("\n")).catch(() => {});
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1600);
  };

  const filters: Array<{ id: LogFilter; label: string }> = [
    { id: "all", label: `Tất cả (${logs.length})` },
    { id: "errors", label: errorCount > 0 ? `Lỗi / Cảnh báo (${errorCount})` : "Lỗi / Cảnh báo" },
    { id: "client", label: "Client & Video" },
    { id: "network", label: "Mạng / Signaling" },
  ];

  return (
    <motion.div
      key="tab-logs"
      variants={viewTransitionVariants}
      initial="hidden"
      animate="visible"
      exit="exit"
      className="rounded-2xl bg-[#13151B] border border-white/[0.06] overflow-hidden"
    >
      <div className="p-5 border-b border-white/[0.06] space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#1A1E2A] text-[#8CA6FF]">
              <Terminal className="h-4 w-4" />
            </div>
            <div className="min-w-0">
              <div className="text-sm font-medium text-[#F4F6FA] flex items-center gap-2">
                <span>Nhật ký kết nối chi tiết</span>
                <span
                  className={`inline-flex items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium border ${
                    clientActive
                      ? "bg-[#6B8AFF]/15 text-[#A5B8FF] border-[#6B8AFF]/30"
                      : "bg-white/[0.04] text-[#8B90A0] border-white/[0.08]"
                  }`}
                >
                  {clientActive ? "Client đang chạy" : "Đang chờ"}
                </span>
              </div>
              <p className="text-[11.5px] text-[#7E8496] truncate">
                {logPath ? `${logPath} · xoay vòng tối đa 3 MB (1 MB × 3)` : "Tự lưu file .log xoay vòng tối đa 3 MB (1 MB × 3)."}
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => { aetherApi.openLogFile().catch(() => {}); }}
              className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] px-3 py-1.5 text-xs text-[#ECEEF2] transition-colors"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              Mở file log
            </button>
            <button
              type="button"
              onClick={handleCopy}
              className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-white/[0.05] hover:bg-white/[0.09] border border-white/[0.08] px-3 py-1.5 text-xs text-[#ECEEF2] transition-colors"
            >
              {copied ? <Check className="h-3.5 w-3.5 text-[#34D399]" /> : <Copy className="h-3.5 w-3.5" />}
              {copied ? "Đã chép" : "Sao chép log"}
            </button>
            <button
              type="button"
              onClick={onClearLogs}
              className="cursor-pointer inline-flex items-center gap-1.5 rounded-xl bg-white/[0.05] hover:bg-[#F87171]/15 border border-white/[0.08] hover:border-[#F87171]/30 px-3 py-1.5 text-xs text-[#D8DCE6] hover:text-[#FCA5A5] transition-colors"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Xóa log
            </button>
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex flex-wrap items-center gap-1.5">
            {filters.map((f) => (
              <button
                key={f.id}
                type="button"
                onClick={() => setFilter(f.id)}
                className={`cursor-pointer rounded-lg px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                  filter === f.id
                    ? "bg-[#6B8AFF]/20 text-[#A5B8FF] border border-[#6B8AFF]/35"
                    : "bg-white/[0.03] text-[#8B90A0] border border-white/[0.06] hover:text-[#ECEEF2]"
                }`}
              >
                {f.label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-3">
            <label className="inline-flex items-center gap-1.5 text-[11.5px] text-[#8B90A0] cursor-pointer select-none">
              <input type="checkbox" checked={autoScroll} onChange={(e) => setAutoScroll(e.target.checked)} className="accent-[#6B8AFF]" />
              Tự cuộn
            </label>
            <div className="relative w-48">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3 w-3 text-[#6E7485]" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Lọc từ khóa…"
                className="w-full rounded-lg bg-[#0B0D12] border border-white/[0.07] focus:border-[#6B8AFF]/70 pl-7 pr-2.5 py-1 text-[11.5px] text-[#ECEEF2] placeholder:text-[#5C6274] focus:outline-none"
              />
            </div>
          </div>
        </div>
      </div>

      <div className="bg-[#0A0C10] px-4 py-3 h-[380px] overflow-y-auto font-mono text-[11.5px] leading-relaxed select-text">
        {filtered.length === 0 ? (
          <div className="h-full flex items-center justify-center text-[#5C6274] text-xs">
            Chưa có dòng log nào khớp bộ lọc.
          </div>
        ) : (
          <div className="space-y-0.5">
            {filtered.map((line, i) => {
              const kind = classifyLog(line);
              const colorClass =
                kind === "error" ? "text-[#FCA5A5]"
                  : kind === "warn" ? "text-[#FCD34D]"
                  : kind === "ok" ? "text-[#6EE7B7]"
                  : "text-[#B8BFCE]";
              return (
                <div key={`${i}-${line.slice(0, 16)}`} className={`whitespace-pre-wrap break-all ${colorClass}`}>
                  {line}
                </div>
              );
            })}
            <div ref={endRef} />
          </div>
        )}
      </div>
    </motion.div>
  );
};
