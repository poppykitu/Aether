import React, { useState } from "react";
import { AnimatePresence } from "motion/react";
import {
  QUALITY_PRESET_BITRATE_KBPS,
  type DisplayInfo,
  type NetworkProbeResult,
  type QualityPreset,
  type StreamSettings,
  type UiStateSnapshot,
  type UpdateSettingsPayload,
} from "../types/aether";
import { SegmentedControl } from "./UiPrimitives";
import { SettingsGeneralTab } from "./settings/SettingsGeneralTab";
import { SettingsStreamTab } from "./settings/SettingsStreamTab";
import { SettingsSecurityTab } from "./settings/SettingsSecurityTab";
import { SettingsSystemTab } from "./settings/SettingsSystemTab";
import { SettingsLogsTab } from "./settings/SettingsLogsTab";

type SettingsTab = "general" | "stream" | "security" | "system" | "logs";

interface SettingsViewProps {
  state: UiStateSnapshot;
  displays: DisplayInfo[];
  probeResult: NetworkProbeResult | null;
  probingNetwork: boolean;
  onProbeNetwork: () => void;
  onUpdateSettings: (payload: UpdateSettingsPayload, toastLabel?: string) => void;
  onRemoveTrustedDevice: (deviceId: string) => void;
  onRegeneratePin: () => void;
  onClearLogs: () => void;
}

export const SettingsView: React.FC<SettingsViewProps> = ({
  state,
  displays,
  probeResult,
  probingNetwork,
  onProbeNetwork,
  onUpdateSettings,
  onRemoveTrustedDevice,
  onRegeneratePin,
  onClearLogs,
}) => {
  const [activeTab, setActiveTab] = useState<SettingsTab>("general");
  const ss = state.stream_settings;
  const customBitrateMbps = Math.max(
    5,
    Math.min(120, Math.round((ss.max_bitrate_kbps ?? 35_000) / 1000)),
  );

  const updateStream = (patch: Partial<StreamSettings>, toastLabel?: string) => {
    onUpdateSettings(
      { stream_settings: { ...ss, ...patch } },
      toastLabel ?? "Đã đồng bộ nóng cấu hình luồng phát",
    );
  };

  const handleQualityPresetChange = (preset: QualityPreset) => {
    if (preset === "auto") {
      updateStream({ quality_preset: "auto", max_bitrate_kbps: null });
    } else if (preset === "custom") {
      updateStream({
        quality_preset: "custom",
        max_bitrate_kbps: customBitrateMbps * 1000,
      });
    } else {
      updateStream({
        quality_preset: preset,
        max_bitrate_kbps: QUALITY_PRESET_BITRATE_KBPS[preset],
      });
    }
  };

  const handleApplyRecommendation = () => {
    if (!probeResult) return;
    updateStream(
      {
        quality_preset: probeResult.recommended_preset,
        max_bitrate_kbps: probeResult.recommended_bitrate_mbps * 1000,
        render_scale: probeResult.recommended_scale,
      },
      `Đã áp dụng gợi ý ${probeResult.recommended_bitrate_mbps} Mbps · Tỉ lệ ${probeResult.recommended_scale}%`,
    );
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-[#F4F6FA]">
            Cài đặt
          </h1>
          <p className="mt-1 text-xs text-[#8B90A0]">
            Các thay đổi được lưu và áp dụng tức thì, đồng bộ đầy đủ như bản Windows.
          </p>
        </div>

        <SegmentedControl<SettingsTab>
          ariaLabel="Danh mục cài đặt"
          value={activeTab}
          onChange={setActiveTab}
          options={[
            { value: "general", label: "Chế độ & Màn hình" },
            { value: "stream", label: "Chất lượng luồng" },
            { value: "security", label: "Bảo mật & Tin cậy" },
            { value: "system", label: "Hệ thống" },
            { value: "logs", label: "Nhật ký" },
          ]}
        />
      </div>

      <AnimatePresence mode="wait">
        {activeTab === "general" && (
          <SettingsGeneralTab
            deviceMode={state.device_mode}
            ss={ss}
            displays={displays}
            onChangeMode={(device_mode) =>
              onUpdateSettings({ device_mode }, "Đã cập nhật chế độ hoạt động")
            }
            onUpdateStream={updateStream}
          />
        )}
        {activeTab === "stream" && (
          <SettingsStreamTab
            ss={ss}
            probeResult={probeResult}
            probingNetwork={probingNetwork}
            onProbeNetwork={onProbeNetwork}
            onUpdateStream={updateStream}
            onQualityPresetChange={handleQualityPresetChange}
            onApplyRecommendation={handleApplyRecommendation}
          />
        )}
        {activeTab === "security" && (
          <SettingsSecurityTab
            state={state}
            onUpdateSettings={onUpdateSettings}
            onRemoveTrustedDevice={onRemoveTrustedDevice}
            onRegeneratePin={onRegeneratePin}
          />
        )}
        {activeTab === "system" && (
          <SettingsSystemTab state={state} onUpdateSettings={onUpdateSettings} />
        )}
        {activeTab === "logs" && (
          <SettingsLogsTab
            logs={state.logs}
            clientActive={Boolean(state.client_session)}
            onClearLogs={onClearLogs}
          />
        )}
      </AnimatePresence>
    </div>
  );
};
