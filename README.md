# Peripheral Battery & Device Hub (v1.0.1)

> **Gỡ bỏ hết bloatware của hãng — 1 bảng điều khiển chuẩn Windows 11 gọn nhẹ (~28 MB) để quản lý pin & kết nối mọi thiết bị ngoại vi.**

[![Release Build & Publish](https://github.com/CAZRALO/PeripheralHub/actions/workflows/release.yml/badge.svg)](https://github.com/CAZRALO/PeripheralHub/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

📥 **Tải bản chính thức mới nhất:** [GitHub Releases](https://github.com/CAZRALO/PeripheralHub/releases/latest)

---

## Tính năng nổi bật (v1.0.1 Release)

- **Giao diện Fluent Design chuẩn Windows 11 (Light / Dark / System Accent)**:
  - Đồng bộ tức thì theo Windows 11 Light/Dark Mode & màu nhấn (Accent Color) của hệ thống.
  - Hiệu ứng nền **Acrylic** (`FlyoutWindow`) và **Mica** + thanh tiêu đề gốc Windows 11 (`MainHubWindow`).
  - Hỗ trợ song ngữ **Tiếng Việt / English** chuyển đổi ngay lập tức.
- **Gắn trực tiếp lên Taskbar (`TaskbarBatteryBarWindow`)**:
  - Hiển thị trực tiếp icon thiết bị + tên rút gọn + `%` pin đổi màu cạnh khay hệ thống, tự giữ Z-order nổi trên `Shell_TrayWnd`, tự động né các widget trên thanh Taskbar (`MusicBar`, `TrafficMonitor`, `Yasb`, Seelen UI / Windhawk) và tự ẩn khi mở app/game toàn màn hình.
  - 3 chế độ vị trí linh hoạt: **Trực tiếp trên thanh Taskbar** (`OnTaskbar`), **Sát mép trên/dưới Taskbar** (`AboveTaskbarEdge`), hoặc **Kéo thả tự do** (`FreeDrag` + `Shift + Kéo` dịch ngang) cho **Seelen UI** / **Windhawk**.
  - Nhận diện & **gộp thông minh thiết bị Dual-Mode / Tri-Mode** (2.4GHz + BLE) thành 1 thẻ duy nhất không trùng lặp.
  - Nút **Mở Shortcut để ghim app lên Taskbar** tạo shortcut Start Menu có `AppUserModelID` và mở sẵn File Explorer để chuột phải chọn **Pin to taskbar**.
- **Native Fluent Quick Flyout & Dynamic System Tray Icon**:
  - 3 kiểu icon khay hệ thống (`Số % + Thanh pin`, `Biểu tượng Pin`, `Vòng tròn Gauge`), tự chọn thiết bị pin thấp nhất hoặc ghim 1 thiết bị yêu thích.
- **1-Click Connect / Disconnect Bluetooth**:
  - Bấm trực tiếp nút kết nối/ngắt kết nối tai nghe, tay cầm Bluetooth ngay trên Flyout hoặc Hub bằng WinRT `AudioPlaybackConnection` & Win32 `BluetoothSetServiceState`.
- **Hỗ trợ đa giao thức & Dongle USB 2.4GHz**:
  - **Bluetooth Classic PnP (`DEVPKEY_Bluetooth_Battery`)** + **BLE GATT Battery Service (`0x180F` / `0x2A19`)**.
  - **Logitech Lightspeed / Bolt / Unifying** (HID++ 2.0: `0x1004` Unified Battery, `0x1000` Status, `0x1001` Voltage).
  - **Razer Wireless** (90-byte Feature Report `0x07/0x80` & `0x84` cho Viper, DeathAdder, Basilisk, Orochi, BlackWidow...).
  - **SteelSeries Wireless** (Arctis Nova / Legacy / Aerox / Prime), **Corsair Slipstream**, **HyperX Wireless**, **ASUS ROG Wireless**, **CompX / Nordic / AULA / VGN / VXE**, **Keychron / QMK Raw HID (`0xA4`)**, **Generic HID Battery**.
  - **Tay cầm Gamepad**: Xbox Wireless (`Windows.Gaming.Input` / XInput), Sony DualSense & DualShock 4 (USB & BT), Nintendo Switch Pro.
- **Ước lượng thời gian còn lại & Lịch sử sạc (SQLite)**:
  - Lưu log cục bộ tại `%LocalAppData%\PeripheralHub\history.db`, biểu đồ tương tác 24H/7D/30D, khử nhiễu cho tai nghe báo pin theo bước nhảy 10%/20%, theo dõi phiên sạc và xuất CSV.
- **Smart Low-Battery Windows 11 Toast**:
  - Cảnh báo ngưỡng Low (20%) & Critical (10%) có nút **Nhắc lại sau 30 phút (Snooze)** và **Tắt báo thiết bị này** ngay trên thông báo Windows.
- **Desktop Slim Widget & Fullscreen Gaming HUD Overlay**:
  - Thanh pin siêu gọn trên Desktop (ngang/dọc, kéo thả, khóa click-through) và phím tắt toàn cục (`Ctrl + Alt + B`) bật HUD xem pin khi chơi game toàn màn hình mà không làm mất focus game.

---

## Tương thích Seelen UI & Windhawk

1. **Seelen UI**:
   - Quick Flyout, Taskbar Battery Bar, Desktop Widget và Gaming Overlay sử dụng `WS_EX_TOOLWINDOW` nên Tiling WM của Seelen UI không bao giờ ép chia khung.
   - Hỗ trợ **FancyToolbar trên đỉnh màn hình (`Top`)**, **Floating Dock**, chế độ **Kéo thả tự do (`FreeDrag`)**, và lắng nghe `TaskbarCreated` để tự khôi phục icon khay khi Seelen UI khởi động lại.
2. **Windhawk**:
   - Hỗ trợ **Taskbar on Top**, **Vertical Taskbar (Left/Right)** và các mod tùy biến tray/dock bằng bộ suy luận `rcWork` + fallback tọa độ con trỏ chuột.

---

## Build, Test & Package từ mã nguồn

Yêu cầu **.NET 10 SDK** trên Windows 10/11:

```powershell
# Chạy toàn bộ Unit Tests (24/24 tests)
dotnet test PeripheralHub.sln -c Release

# Chạy ứng dụng
dotnet run --project src/PeripheralHub.App -c Release

# Đóng gói bản chính thức Release (tạo thư mục dist/PeripheralHub-v1.0.1-win-x64 và file ZIP)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

## Giấy phép

Phát hành theo giấy phép [MIT License](LICENSE).
