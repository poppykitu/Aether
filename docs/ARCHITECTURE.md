# Kiến trúc & Quy tắc Code Aether

Tài liệu quy định kiến trúc phụ thuộc, ranh giới module và cổng chất lượng cho toàn bộ workspace Aether. Mọi đóng góp/chỉnh sửa phải tuân theo tài liệu này để tránh phình to và trùng lặp logic.

## 1. Sơ đồ phụ thuộc (một chiều)

```mermaid
flowchart BT
    proto["aether-proto<br/>kiểu dữ liệu, giao thức, settings, host_ipc"]
    nat["aether-nat<br/>STUN, ICE, signaling client, TURN"]
    core["aether-client-core<br/>kết nối, RxPump, reconnect"]
    native["aether-win-native<br/>FFI Windows (DXGI, NVENC, VDD, WASAPI, Input)"]
    host["aether-host<br/>dịch vụ host Windows"]
    client["aether-client<br/>cửa sổ stream PC"]
    jni["aether-android-jni<br/>cầu nối JNI Android"]
    win["aether-windows<br/>ứng dụng desktop Tauri v2"]
    nat --> proto
    core --> nat
    host --> nat
    host --> native
    client --> core
    client --> native
    jni --> core
    win -. "chạy tiến trình" .-> host
    win -. "chạy tiến trình" .-> client
```

**Quy tắc phụ thuộc bắt buộc:**
- Mũi tên chỉ đi một chiều từ dưới lên trên; không tạo vòng phụ thuộc.
- `aether-proto` không phụ thuộc bất kỳ crate nội bộ nào.
- Ứng dụng (`apps/aether-windows`, `apps/aether-android`) chỉ nối dây UI và tiến trình, **không** chứa logic mạng, NAT hay giao thức stream.

## 2. Quy tắc viết code

1. **`main.rs` mỏng:** Chỉ khởi tạo logging/config và nối dây (mục tiêu ≤ 60 dòng), không chứa logic nghiệp vụ.
2. **Mỗi tệp một trách nhiệm:** Tệp mới vượt quá ~400 dòng phải tách theo trách nhiệm.
3. **Xử lý lỗi chuẩn:** Crate thư viện dùng `thiserror`, binary dùng `anyhow`. Không dùng `.unwrap()` / `.expect()` ngoài `#[cfg(test)]`.
4. **Tính năng Windows nằm sau trait:** Giống `HostInputSink` và `VirtualDisplayDriver`, các phần phụ thuộc phần cứng/GPU phải đứng sau trait để chạy unit test không cần GPU.
5. **Đồng bộ UI ↔ Tauri ↔ Rust:** Tên lệnh `#[tauri::command]` ↔ hàm trong `aetherApi` ↔ kiểu TypeScript phải ánh xạ 1-1. `StreamSettings` dùng một struct nguồn chuẩn trong `aether-proto` và có test đối chiếu JSON với TS/Kotlin.
6. **Không thêm biến môi trường rời rạc:** Cấu hình runtime của host đi qua file `HostConfig` JSON (một biến `AETHER_HOST_CONFIG` duy nhất) và kênh IPC `HostEvent` / `HostCommand` (stdin/stdout NDJSON).
7. **Không thêm `#[allow(...)]` mới** nếu không có lý do ghi chú rõ ràng. Mọi thay đổi hành vi phải đi kèm test.

## 3. Quy trình GitNexus bắt buộc

- **Trước khi viết mới:** Kiểm tra bằng `node .gitnexus/run.cjs query` / `context` và đọc danh mục tái dùng để tránh viết lại những gì đã có (`PermissionGate`, `ReliableControlChannel`, `SignalingClient`, `aether-client-core`, v.v.).
- **Trước khi sửa symbol:** Chạy `node .gitnexus/run.cjs impact "<symbol>" --direction upstream --repo .`. Nếu `HIGH`/`CRITICAL` phải cảnh báo; nếu `UNKNOWN` phải xác nhận caller bằng tìm kiếm văn bản.
- **Trước khi hoàn tất/commit:** Chạy `.\scripts\check.ps1` (bao gồm `gitnexus detect-changes --scope all`).

## 4. Cổng kiểm tra chất lượng (`scripts/check.ps1`)

Mọi giai đoạn chỉ được xem là xong khi `powershell -ExecutionPolicy Bypass -File .\scripts\check.ps1` chạy qua không lỗi:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --offline --all-targets -- -D warnings`
- `cargo test --workspace --offline`
- `npm.cmd --prefix apps/aether-windows run build` (`tsc && vite build`)
- `node .gitnexus/run.cjs detect-changes --scope all --repo .`

## 5. Danh mục module chuẩn để tái dùng

| Module | Vai trò |
| --- | --- |
| `aether_proto::settings` | `StreamSettings` & `HostConfig` JSON chuẩn dùng chung giữa UI, Host và Client |
| `aether_proto::host_ipc` | Kênh NDJSON `HostEvent` / `HostCommand` & mã hóa PIN LAN trong Noise XX Message 3 |
| `aether_client_core::{connect,session}` | Kết nối Direct/LAN/Signaling + `StreamSession` dùng chung cho PC client và Android JNI |
| `aether_host::security` | `LanPinGate` (PIN 6 số, khóa 60s/3 lần sai) & `ApprovalGate` (tự tin cậy cùng tài khoản, duyệt khách 20s) |
| `aether_host::capture` | Trait `CaptureSource` & `acquire_with_recovery` tự phục hồi DXGI `ACCESS_LOST` |
| `aether_windows::{tray,autostart,host_ipc}` | System Tray chạy nền, khóa Registry khởi động cùng Windows, đọc sự kiện Host IPC |
