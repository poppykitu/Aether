# Aether Design System & UX Guidelines (`style.md`)

Tài liệu quy chuẩn thiết kế tối giản, hiện đại dùng chung cho **Aether Android** (`apps/aether-android`) và **Aether Windows** (`apps/aether-windows`).

---

## 1. Nguyên tắc UX cốt lõi (UX First)

1. **Zero-Typing Onboarding (Hạn chế tối đa nhập liệu)**
   - Không hiển thị form nhập IP, STUN, Signaling URL hay Device ID ở màn hình chính.
   - Chỉ yêu cầu 1 hành động rõ ràng để bắt đầu: **Quét / Tạo mã QR** (`aether://pair?...`) hoặc **Đăng nhập 1 chạm** (Google / Dev Quick Login).
2. **Smart Defaults (Mặc định thông minh)**
   - Các thông số kỹ thuật (`120 FPS`, `Codec: Tự động`, `VDD: Bật`, `HUD: Bật`) được cấu hình sẵn tối ưu. Người dùng phổ thông không cần chỉnh bất kỳ thông số nào trước khi kết nối.
3. **1-Tap Connect (Chạm là kết nối)**
   - Danh sách thiết bị hiển thị trực diện ngay sau khi đăng nhập. Mỗi máy tính là một thẻ gọn, chạm vào thẻ hoặc nút **Kết nối** là vào phiên stream ngay.
4. **Progressive Disclosure (Ẩn độ phức tạp)**
   - Các tùy chọn mạng nâng cao (Direct LAN IP, Signaling URL, STUN Server) được thu gọn mặc định trong Drawer / Modal Cài đặt, chỉ mở ra khi người dùng chủ động bấm.
5. **No Silent Dead-ends**
   - Mọi trạng thái rỗng (Empty) hoặc lỗi (Error) đều có thông báo ngắn gọn bằng ngôn ngữ tự nhiên và nút hành động trực tiếp (**Làm mới**, **Quét QR**, **Thử lại**).

---

## 2. Bảng màu (Color Tokens — Dark-First)

| Token | Hex | Mục đích sử dụng |
|---|---|---|
| `Background` | `#0B0E14` | Nền chính toàn ứng dụng |
| `Surface` | `#131824` | Nền Card, Dialog, Bottom Sheet / Drawer |
| `SurfaceElevated` | `#1C2333` | Nền chip, badge trung tính, icon container |
| `Border` | `#232B3D` | Viền hairline `1dp` / `1px` mặc định |
| `BorderStrong` | `#313D56` | Viền nút phụ (Outlined) và vùng tương tác nổi bật |
| `Primary` | `#4F8CFF` | Màu nhấn chính (Primary CTA, active chip, icon chính) |
| `PrimaryPressed` | `#3A78EE` | Trạng thái nhấn / hover của Primary |
| `OnPrimary` | `#FFFFFF` | Chữ/icon trên nền `Primary` |
| `TextPrimary` | `#E6EDF3` | Tiêu đề, tên thiết bị, nội dung chính |
| `TextSecondary` | `#8B949E` | Mô tả phụ, thông số FPS/Codec, label |
| `TextMuted` | `#6E7681` | Ghi chú phụ, placeholder |
| `Success` | `#3FB950` | Trạng thái Online / Sẵn sàng |
| `SuccessBg` | `rgba(63, 185, 80, 0.12)` | Nền pill badge Online |
| `Warning` | `#D29922` | Cảnh báo nhẹ |
| `Error` | `#F85149` | Lỗi kết nối, nút Đăng xuất |
| `ErrorBg` | `rgba(248, 81, 73, 0.12)` | Nền banner lỗi |

### CSS Variables gợi ý cho Windows (`apps/aether-windows`)
```css
:root {
  --bg: #0b0e14;
  --surface: #131824;
  --surface-elevated: #1c2333;
  --border: #232b3d;
  --border-strong: #313d56;
  --primary: #4f8cff;
  --primary-hover: #3a78ee;
  --text-primary: #e6edf3;
  --text-secondary: #8b949e;
  --text-muted: #6e7681;
  --success: #3fb950;
  --success-bg: rgba(63, 185, 80, 0.12);
  --warning: #d29922;
  --error: #f85149;
  --error-bg: rgba(248, 81, 73, 0.12);
}
```

---

## 3. Typography

- **Font**: Sans-serif hệ thống (`Inter`, `Segoe UI` trên Windows, `Roboto` trên Android). Số liệu kỹ thuật dùng `tabular-nums` khi cần căn thẳng hàng.
- **Thang chữ**:
  - `headlineLarge`: `28px`, `line-height: 34px`, `Bold (700)`, `letter-spacing: -0.5px` (Tên app ở màn Auth).
  - `headlineMedium`: `22px`, `line-height: 28px`, `SemiBold (600)`, `letter-spacing: -0.25px` (Tiêu đề màn hình / Modal).
  - `titleMedium`: `16px`, `line-height: 22px`, `SemiBold (600)` (Tên thiết bị trong Card, tiêu đề Dialog).
  - `bodyLarge`: `15px`, `line-height: 22px`, `Regular (400)` (Tên tùy chọn trong Settings).
  - `bodyMedium`: `14px`, `line-height: 20px`, `Regular (400)`, màu `TextSecondary` (Mô tả, thông báo lỗi).
  - `labelLarge`: `14px`, `line-height: 20px`, `SemiBold (600)` (Chữ trong nút, tiêu đề nhóm).
  - `labelSmall`: `12px`, `line-height: 16px`, `Medium (500)`, màu `TextSecondary` (Badge, metadata phụ).

---

## 4. Khoảng cách, Bo góc & Độ cao (Spacing & Shape)

- **Lề màn hình**: `20px–24px` theo chiều ngang.
- **Khoảng cách giữa các phần tử**: `8px` (chip/inline), `12px` (danh sách card), `16px–20px` (giữa các section).
- **Bo góc (Border Radius)**:
  - Nút chính / Input: `12px` – `16px`.
  - Card thiết bị / Panel: `20px` – `24px`.
  - Icon container: `12px` – `14px`.
  - Badge / Pill / Account chip: `999px` (pill).
- **Độ cao nút chính**: `48px` – `56px` (vùng chạm rộng, dễ bấm).
- **Viền (Border)**: Ưu tiên viền mảnh `1px solid #232B3D` thay cho drop-shadow nặng nề để giữ cảm giác phẳng, sắc nét.

---

## 5. Quy chuẩn Component

### `AuthScreen` (Màn hình chào / Đăng nhập)
- Căn giữa thoáng đãng, không sidebar phức tạp khi chưa đăng nhập.
- Gồm: Icon thương hiệu (`72px`, bo `22px`) + Tên **Aether** + Tagline tối đa 2 dòng.
- Tối đa 2 nút hành động chính xếp dọc (`Primary` + `Outlined`), kèm 1 nút nhỏ mở Cài đặt server ở dưới cùng.

### `DeviceCard` (Thẻ thiết bị)
- Bố cục 3 cột: `[Icon Box 44px]` — `[Tên máy + Hàng trạng thái]` — `[Nút Kết nối gọn]`.
- Tên máy cho phép tối đa `2 dòng` (`maxLines = 2`) để không bị cắt cụt tên card đồ họa/CPU dài.
- Hàng trạng thái gồm `StatusBadge("Online")` (chấm xanh `#3FB950` + chữ ngắn) và tóm tắt cấu hình (`120 FPS · Tự động`).
- Toàn bộ Card và nút **Kết nối** đều nhận sự kiện click.

### `StatusBadge`
- Pill `999px`, padding `10px x 4px`, chấm tròn `7px` + nhãn `12px SemiBold` ngắn gọn (1–2 từ: `Online`, `P2P`, `LAN`, `Host`).

### `Settings` (Sheet / Drawer)
- Dùng `FilterChip` chọn 1 chạm cho các nhóm ít lựa chọn (`60 / 90 / 120 FPS`, `Tự động / HEVC / H.264 / AV1`, `Gốc / 1440p / 1080p / 720p`).
- Giữ nhãn chip ngắn gọn để **tất cả các chip trong 1 nhóm nằm trên cùng 1 hàng**, tránh rớt dòng lẻ loi.
- Nhóm tùy chọn mạng nâng cao đặt trong accordion đóng mặc định.

---

## 6. Checklist tự kiểm tra UI/UX trước khi chốt

- [ ] **Không bắt nhập liệu thừa**: Mở app lần đầu có vào được ngay bằng 1 chạm hoặc QR không?
- [ ] **Không cắt chữ (Truncation)**: Tên thiết bị dài và thông số có hiển thị đủ trên độ rộng nhỏ (`360dp` mobile / `900px` desktop) không?
- [ ] **Không rớt chip lẻ**: Các hàng `FilterChip` / `Segmented` có cân đối trên 1 hàng không?
- [ ] **Độ tương phản hệ thống**: Thanh trạng thái (Android) / thanh tiêu đề (Windows) có dùng icon/chữ sáng trên nền `#0B0E14` không?
- [ ] **Accessibility**: Mọi nút chỉ có icon đều có `contentDescription` / `aria-label` rõ ràng.
