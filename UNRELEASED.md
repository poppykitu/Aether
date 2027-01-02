# Unreleased

### Tính năng mới
-

### Sửa lỗi
- Gửi `Disconnect` 2 đợt cách nhau `80ms` và tăng thời gian chờ `Renegotiate` từ `250ms` lên `1500ms` trong `mac_stream_pump.rs` / `mac_runner.rs` để Host Windows kịp giải phóng phiên VDD/DXGI khi đổi cài đặt trên Menu Bar (tránh bị timeout 3 lượt liên tiếp `ConnectAnswer`).
- Sửa lỗi đổi màn hình không chuyển trên Host (`session_capture_pool.rs`, `session.rs`, `session_handshake.rs`, `stream_types.rs`, `mac_runner.rs`, `mac_stream_pump.rs`):
  - Thêm cờ `supports_hot_display_switch` (`#[serde(default)]`) vào `NegotiatedStreamConfig` để macOS client chỉ gửi hot-switch khi Host thực sự hỗ trợ `DisplaySwitchCmd` (Host cũ tự fallback sang `Renegotiate`).
  - Khi rời VDD sang màn hình vật lý trên Host, xóa slot VDD/standby và gọi `vdd.detach_active()` trước rồi mới mở lại `DxgiCaptureSource` (kèm retry ngắn và fallback màn chính `0`), tránh va chạm `old_idx == target_idx` và lỗi lệch chỉ số DXGI sau khi gỡ VDD.
  - Reset `encoder` khi đổi màn hình thành công để luôn phát IDR + SPS/PPS/VPS mới, đồng thời bổ sung log chẩn đoán kết quả switch.

### Tối ưu
-

### Thay đổi khác
- Cho phép chạy `workflow_dispatch` ở chế độ build artifact test (để trống `release_tag`) trong `.github/workflows/build-windows-exe.yml` mà không upload đè lên GitHub Release.
