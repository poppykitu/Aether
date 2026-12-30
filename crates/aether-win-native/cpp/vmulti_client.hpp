#pragma once

#include <windows.h>
#include <hidsdi.h>
#include <hidpi.h>
#include <setupapi.h>
#include <algorithm>
#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>

// Protocol constants & packed report structs matching djpnewton/vmulti,
// X9VoiD/vmulti-bin (Pentablet HID), and xaviersykora/vmulti-win11 (Windows 10 & 11).
namespace aether_vmulti {

constexpr USHORT VMULTI_VID = 0x00FF;
constexpr USHORT VMULTI_PID = 0xBACC;
constexpr USAGE  VMULTI_USAGE_PAGE = 0xFF00;
constexpr USAGE  VMULTI_CONTROL_USAGE = 0x0001;

constexpr BYTE REPORTID_MTOUCH         = 0x01;
constexpr BYTE REPORTID_MOUSE          = 0x03;
constexpr BYTE REPORTID_RELATIVE_MOUSE = 0x04;
constexpr BYTE REPORTID_DIGI_PEN       = 0x05;
constexpr BYTE REPORTID_CONTROL        = 0x40;
constexpr ULONG CONTROL_REPORT_SIZE    = 0x41;

constexpr BYTE MOUSE_BUTTON_1 = 0x01;
constexpr BYTE MOUSE_BUTTON_2 = 0x02;
constexpr BYTE MOUSE_BUTTON_3 = 0x04;

constexpr BYTE MULTI_TIPSWITCH_BIT  = 0x01;
constexpr BYTE MULTI_IN_RANGE_BIT   = 0x02;
constexpr BYTE MULTI_CONFIDENCE_BIT = 0x04;

constexpr BYTE PEN_TIPSWITCH_BIT = 0x01;
constexpr BYTE PEN_IN_RANGE_BIT  = 0x10;

#pragma pack(push, 1)
struct ControlReportHeader {
    BYTE ReportID;
    BYTE ReportLength;
};

struct MouseReport {
    BYTE   ReportID;
    BYTE   Button;
    USHORT XValue;
    USHORT YValue;
    BYTE   WheelPosition;
};

// X9VoiD/vmulti-bin (Pentablet HID) COL01 uses Report ID 0x09 (8 bytes: +16-bit pressure).
struct PentabletMouseReport {
    BYTE   ReportID;
    BYTE   Button;
    USHORT XValue;
    USHORT YValue;
    USHORT Pressure;
};

struct RelativeMouseReport {
    BYTE ReportID;
    BYTE Button;
    BYTE XValue;
    BYTE YValue;
    BYTE WheelPosition;
};

// X9VoiD/vmulti-bin (Pentablet HID) COL03/COL04 exposes a Windows Ink Pen Digitizer (10 bytes).
struct WindowsInkPenReport {
    BYTE   ReportID; // 0x05
    BYTE   Status;   // bit 0 (0x01) = TipSwitch, bit 4 (0x10) = InRange
    USHORT XValue;   // 0..32767
    USHORT YValue;   // 0..32767
    USHORT Pressure; // 0..8191
    CHAR   TiltX;    // 0
    CHAR   TiltY;    // 0
};

struct TouchContact {
    BYTE   Status;
    BYTE   ContactID;
    USHORT XValue;
    USHORT YValue;
    USHORT Width;
    USHORT Height;
};

struct MultiTouchReport {
    BYTE         ReportID;
    TouchContact Touch[2];
    BYTE         ActualCount;
};
#pragma pack(pop)

struct DiscoveredCaps {
    std::string control_path;
    bool has_multitouch = false;
    bool has_pen_digitizer = false;
    BYTE pen_report_id = REPORTID_DIGI_PEN;
    bool has_abs_mouse = false;
    BYTE abs_mouse_report_id = REPORTID_MOUSE;
    USHORT abs_mouse_report_len = sizeof(MouseReport);
    bool has_rel_mouse = false;
};

class VMultiClient {
public:
    VMultiClient() = default;
    ~VMultiClient() { disconnect(); }

    VMultiClient(const VMultiClient&) = delete;
    VMultiClient& operator=(const VMultiClient&) = delete;

    // Attempts to discover capabilities and open the vmulti vendor control HID interface.
    // Throttles retries while disconnected so the input hot path stays fast.
    bool ensure_connected() {
        if (h_control_ != INVALID_HANDLE_VALUE) {
            return true;
        }
        const ULONGLONG now = GetTickCount64();
        if (last_probe_ms_ != 0 && (now - last_probe_ms_) < 3000) {
            return false;
        }
        last_probe_ms_ = now;
        DiscoveredCaps caps{};
        HANDLE h = discover_and_open(caps);
        if (h != INVALID_HANDLE_VALUE) {
            h_control_ = h;
            caps_ = std::move(caps);
            return true;
        }
        return false;
    }

    bool is_connected() const {
        return h_control_ != INVALID_HANDLE_VALUE;
    }

    bool has_multitouch() const {
        return caps_.has_multitouch;
    }

    bool has_pen_digitizer() const {
        return caps_.has_pen_digitizer;
    }

    bool has_abs_mouse() const {
        return caps_.has_abs_mouse;
    }

    bool has_rel_mouse() const {
        return caps_.has_rel_mouse;
    }

    void disconnect() {
        if (h_control_ != INVALID_HANDLE_VALUE) {
            CloseHandle(h_control_);
            h_control_ = INVALID_HANDLE_VALUE;
        }
        caps_ = DiscoveredCaps{};
        buttons_ = 0;
    }

    bool send_mouse_abs(USHORT x_32767, USHORT y_32767, BYTE wheel_delta = 0) {
        if (!ensure_connected() || !caps_.has_abs_mouse) return false;
        BYTE buf[CONTROL_REPORT_SIZE]{};
        auto* hdr = reinterpret_cast<ControlReportHeader*>(buf);
        hdr->ReportID = REPORTID_CONTROL;

        const USHORT cx = std::min<USHORT>(x_32767, 0x7FFF);
        const USHORT cy = std::min<USHORT>(y_32767, 0x7FFF);

        if (caps_.abs_mouse_report_id == 0x09 &&
            caps_.abs_mouse_report_len == sizeof(PentabletMouseReport)) {
            hdr->ReportLength = sizeof(PentabletMouseReport);
            auto* rpt = reinterpret_cast<PentabletMouseReport*>(buf + sizeof(ControlReportHeader));
            rpt->ReportID = 0x09;
            rpt->Button = buttons_;
            rpt->XValue = cx;
            rpt->YValue = cy;
            rpt->Pressure = (buttons_ & MOUSE_BUTTON_1) ? 4096 : 0;
        } else {
            hdr->ReportLength = sizeof(MouseReport);
            auto* rpt = reinterpret_cast<MouseReport*>(buf + sizeof(ControlReportHeader));
            rpt->ReportID = caps_.abs_mouse_report_id;
            rpt->Button = buttons_;
            rpt->XValue = cx;
            rpt->YValue = cy;
            rpt->WheelPosition = wheel_delta;
        }

        return write_report(false, buf);
    }

    bool send_mouse_abs_button(USHORT x_32767, USHORT y_32767, uint8_t button_index, bool pressed) {
        BYTE bit = 0;
        switch (button_index) {
            case 0: bit = MOUSE_BUTTON_1; break;
            case 1: bit = MOUSE_BUTTON_2; break;
            case 2: bit = MOUSE_BUTTON_3; break;
            default: return false;
        }
        if (pressed) buttons_ |= bit;
        else buttons_ &= ~bit;
        return send_mouse_abs(x_32767, y_32767, 0);
    }

    bool send_mouse_rel(int32_t dx, int32_t dy, int8_t wheel_delta = 0) {
        if (!ensure_connected() || !caps_.has_rel_mouse) return false;
        bool ok = true;
        int32_t rem_x = dx;
        int32_t rem_y = dy;
        int8_t rem_w = wheel_delta;
        do {
            int32_t step_x = std::clamp(rem_x, -127, 127);
            int32_t step_y = std::clamp(rem_y, -127, 127);
            int8_t step_w = rem_w;

            BYTE buf[CONTROL_REPORT_SIZE]{};
            auto* hdr = reinterpret_cast<ControlReportHeader*>(buf);
            hdr->ReportID = REPORTID_CONTROL;
            hdr->ReportLength = sizeof(RelativeMouseReport);

            auto* rpt = reinterpret_cast<RelativeMouseReport*>(buf + sizeof(ControlReportHeader));
            rpt->ReportID = REPORTID_RELATIVE_MOUSE;
            rpt->Button = buttons_;
            rpt->XValue = static_cast<BYTE>(static_cast<int8_t>(step_x));
            rpt->YValue = static_cast<BYTE>(static_cast<int8_t>(step_y));
            rpt->WheelPosition = static_cast<BYTE>(step_w);

            if (!write_report(false, buf)) {
                ok = false;
                break;
            }
            rem_x -= step_x;
            rem_y -= step_y;
            rem_w = 0;
        } while (rem_x != 0 || rem_y != 0);
        return ok;
    }

    bool send_mouse_button(uint8_t button_index, bool pressed) {
        BYTE bit = 0;
        switch (button_index) {
            case 0: bit = MOUSE_BUTTON_1; break;
            case 1: bit = MOUSE_BUTTON_2; break;
            case 2: bit = MOUSE_BUTTON_3; break;
            default: return false;
        }
        if (pressed) buttons_ |= bit;
        else buttons_ &= ~bit;
        return send_mouse_rel(0, 0, 0);
    }

    bool send_pen_tap_or_move(USHORT x_32767, USHORT y_32767, uint8_t phase) {
        if (!ensure_connected() || !caps_.has_pen_digitizer) return false;
        const USHORT cx = std::min<USHORT>(x_32767, 0x7FFF);
        const USHORT cy = std::min<USHORT>(y_32767, 0x7FFF);

        auto send_pen_state = [&](BYTE status, USHORT pressure) -> bool {
            BYTE buf[CONTROL_REPORT_SIZE]{};
            auto* hdr = reinterpret_cast<ControlReportHeader*>(buf);
            hdr->ReportID = REPORTID_CONTROL;
            hdr->ReportLength = sizeof(WindowsInkPenReport);

            auto* rpt = reinterpret_cast<WindowsInkPenReport*>(buf + sizeof(ControlReportHeader));
            rpt->ReportID = caps_.pen_report_id;
            rpt->Status = status;
            rpt->XValue = cx;
            rpt->YValue = cy;
            rpt->Pressure = pressure;
            rpt->TiltX = 0;
            rpt->TiltY = 0;
            return write_report(false, buf);
        };

        if (phase <= 1) {
            // Down (0) or Move (1): TipSwitch + InRange with moderate pressure
            return send_pen_state(PEN_TIPSWITCH_BIT | PEN_IN_RANGE_BIT, 4096);
        }
        // Up (2) or Cancel (3): lift tip while in range, then exit range immediately
        // so Windows commits the tap and triggers Touch Keyboard / Lock Screen PIN pad.
        bool ok = send_pen_state(PEN_IN_RANGE_BIT, 0);
        if (ok) {
            ok = send_pen_state(0x00, 0);
        }
        return ok;
    }

    bool send_multitouch(const TouchContact* contacts, BYTE count) {
        if (count == 0 || !contacts) return false;
        if (!ensure_connected() || !caps_.has_multitouch) return false;

        int sent = 0;
        while (sent < count) {
            BYTE buf[CONTROL_REPORT_SIZE]{};
            auto* hdr = reinterpret_cast<ControlReportHeader*>(buf);
            hdr->ReportID = REPORTID_CONTROL;
            hdr->ReportLength = sizeof(MultiTouchReport);

            auto* rpt = reinterpret_cast<MultiTouchReport*>(buf + sizeof(ControlReportHeader));
            rpt->ReportID = REPORTID_MTOUCH;
            std::memcpy(&rpt->Touch[0], &contacts[sent], sizeof(TouchContact));
            if (sent <= count - 2) {
                std::memcpy(&rpt->Touch[1], &contacts[sent + 1], sizeof(TouchContact));
            }
            rpt->ActualCount = (sent == 0) ? count : 0;

            if (!write_report(true, buf)) {
                return false;
            }
            sent += 2;
        }
        return true;
    }

private:
    bool write_report(bool use_set_output_report, BYTE* buf) {
        if (h_control_ == INVALID_HANDLE_VALUE) return false;
        BOOL ok = FALSE;
        if (use_set_output_report) {
            ok = HidD_SetOutputReport(h_control_, buf, CONTROL_REPORT_SIZE);
        } else {
            DWORD written = 0;
            ok = WriteFile(h_control_, buf, CONTROL_REPORT_SIZE, &written, nullptr);
        }
        if (!ok) {
            // Driver may have been removed or restarted; drop handle so we re-probe cleanly.
            disconnect();
            return false;
        }
        return true;
    }

    // Clean two-pass HID discovery:
    // Pass 1 opens every present HID interface with dwDesiredAccess=0 so mouclass.sys
    // never blocks querying COL01/COL02 with ERROR_ACCESS_DENIED.
    // Pass 2 opens only the vendor control collection (0xFF00 / 0x0001) with R/W access.
    static HANDLE discover_and_open(DiscoveredCaps& out) {
        out = DiscoveredCaps{};
        GUID hid_guid{};
        HidD_GetHidGuid(&hid_guid);

        HDEVINFO dev_info = SetupDiGetClassDevsA(
            &hid_guid, nullptr, nullptr, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if (dev_info == INVALID_HANDLE_VALUE) {
            return INVALID_HANDLE_VALUE;
        }

        SP_DEVICE_INTERFACE_DATA if_data{};
        if_data.cbSize = sizeof(if_data);

        for (DWORD idx = 0; SetupDiEnumDeviceInterfaces(dev_info, nullptr, &hid_guid, idx, &if_data); ++idx) {
            DWORD req_size = 0;
            SetupDiGetDeviceInterfaceDetailA(dev_info, &if_data, nullptr, 0, &req_size, nullptr);
            if (req_size == 0 || req_size > 2048) continue;

            BYTE detail_buf[2048]{};
            auto* detail = reinterpret_cast<SP_DEVICE_INTERFACE_DETAIL_DATA_A*>(detail_buf);
            detail->cbSize = sizeof(SP_DEVICE_INTERFACE_DETAIL_DATA_A);
            if (!SetupDiGetDeviceInterfaceDetailA(dev_info, &if_data, detail, req_size, nullptr, nullptr)) {
                continue;
            }

            HANDLE h = CreateFileA(
                detail->DevicePath,
                0, // Query-only: bypasses exclusive mouclass.sys lock on mouse collections
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                nullptr,
                OPEN_EXISTING,
                0,
                nullptr);
            if (h == INVALID_HANDLE_VALUE) continue;

            HIDD_ATTRIBUTES attrs{};
            attrs.Size = sizeof(attrs);
            if (HidD_GetAttributes(h, &attrs) &&
                attrs.VendorID == VMULTI_VID &&
                attrs.ProductID == VMULTI_PID) {
                PHIDP_PREPARSED_DATA preparsed = nullptr;
                if (HidD_GetPreparsedData(h, &preparsed)) {
                    HIDP_CAPS caps{};
                    if (HidP_GetCaps(preparsed, &caps) == HIDP_STATUS_SUCCESS) {
                        BYTE first_report_id = 0;
                        if (caps.NumberInputButtonCaps > 0) {
                            USHORT blen = 1;
                            HIDP_BUTTON_CAPS bc{};
                            if (HidP_GetButtonCaps(HidP_Input, &bc, &blen, preparsed) == HIDP_STATUS_SUCCESS) {
                                first_report_id = bc.ReportID;
                            }
                        }

                        if (caps.UsagePage == VMULTI_USAGE_PAGE &&
                            caps.Usage == VMULTI_CONTROL_USAGE &&
                            out.control_path.empty()) {
                            out.control_path = detail->DevicePath;
                        } else if (caps.UsagePage == 0x000D && caps.Usage == 0x0004) {
                            out.has_multitouch = true;
                        } else if (caps.UsagePage == 0x000D &&
                                   caps.Usage == 0x0001 &&
                                   caps.InputReportByteLength == sizeof(WindowsInkPenReport) &&
                                   !out.has_pen_digitizer) {
                            out.has_pen_digitizer = true;
                            out.pen_report_id = first_report_id ? first_report_id : REPORTID_DIGI_PEN;
                        } else if (caps.UsagePage == 0x0001 && caps.Usage == 0x0002) {
                            if (caps.InputReportByteLength >= sizeof(MouseReport) &&
                                !out.has_abs_mouse) {
                                out.has_abs_mouse = true;
                                out.abs_mouse_report_id = first_report_id ? first_report_id : REPORTID_MOUSE;
                                out.abs_mouse_report_len = caps.InputReportByteLength;
                            } else if (caps.InputReportByteLength == sizeof(RelativeMouseReport)) {
                                out.has_rel_mouse = true;
                            }
                        }
                    }
                    HidD_FreePreparsedData(preparsed);
                }
            }
            CloseHandle(h);
        }

        SetupDiDestroyDeviceInfoList(dev_info);

        if (out.control_path.empty()) {
            return INVALID_HANDLE_VALUE;
        }
        return CreateFileA(
            out.control_path.c_str(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            nullptr,
            OPEN_EXISTING,
            0,
            nullptr);
    }

    HANDLE h_control_ = INVALID_HANDLE_VALUE;
    DiscoveredCaps caps_{};
    BYTE buttons_ = 0;
    ULONGLONG last_probe_ms_ = 0;
};

} // namespace aether_vmulti
