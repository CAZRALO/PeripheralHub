# Peripheral Battery & Device Hub (v2.0.0 — Rust Native)

> **Gỡ bỏ hết bloatware của hãng — 1 file `.exe` Rust Native (`1.80 MB`, ZIP `0.99 MB`, không cần cài .NET Runtime) để quản lý pin & kết nối mọi thiết bị ngoại vi trên Windows 11.**

[![Release Build & Publish](https://github.com/CAZRALO/PeripheralHub/actions/workflows/release.yml/badge.svg)](https://github.com/CAZRALO/PeripheralHub/actions/workflows/release.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

📥 **Tải bản chính thức mới nhất:** [GitHub Releases](https://github.com/CAZRALO/PeripheralHub/releases/latest)

---

## So sánh thực tế C# WPF (v1.0.1) → Rust Native (v2.0.0)

| Chỉ số (đo trực tiếp trên máy Windows) | C# WPF / .NET 10 (`v1.0.1`) | Rust Native Win32 + Direct2D (`v2.0.0`) |
| :--- | :--- | :--- |
| **Dung lượng file / thư mục** | 28.2 MB (cần cài sẵn .NET 10 Runtime ~150+ MB) | **1.80 MB** (`PeripheralHub.exe` độc lập, **0 runtime**) |
| **File ZIP phát hành** | 7.73 MB | **0.99 MB** *(nhẹ hơn ~7.8x)* |
| **RAM Working Set (sau trim)** | 16.05 MB | **1.01 MB** *(nhẹ hơn ~15.9x)* |
| **RAM Private Commit** | 149.95 MB | **36.39 MB** *(nhẹ hơn ~4.1x)* |

---

## Tính năng nổi bật (v2.0.0 — Full Parity)

- **100% Native Win32 + Direct2D + DirectWrite + WinRT (không WebView, không .NET)**:
  - Đồng bộ tức thì theo Windows 11 Light/Dark Mode & màu nhấn (Accent Color).
  - Hiệu ứng nền **Acrylic** (`FlyoutWindow`) và **Mica** (`MainHubWindow`), bo góc DWM gốc.
  - Hỗ trợ song ngữ **Tiếng Việt / English** chuyển đổi ngay lập tức.
  - Tương thích ngược hoàn toàn dữ liệu cũ `%LocalAppData%\PeripheralHub\settings.json` và `history.db` (SQLite bundled).
- **Gắn trực tiếp lên Taskbar (`TaskbarBarWindow`)**:
  - 3 chế độ vị trí (`OnTaskbar`, `AboveTaskbarEdge`, `FreeDrag` + `Shift + Kéo`), 3 kiểu hiển thị (`Icon + Tên ngắn + %`, `Icon + %`, `Icon + Thanh pin`).
  - Tự né widget trên thanh Taskbar (`MusicBar`, `TrafficMonitor`, `Yasb`, Seelen UI / Windhawk), tự ẩn khi mở app/game toàn màn hình, tự giữ Z-order qua `SetWinEventHook`.
  - Nhận diện & **gộp thông minh thiết bị Dual-Mode** (2.4GHz + BLE) thành 1 thẻ duy nhất.
- **Native Fluent Quick Flyout & Dynamic System Tray Icon**:
  - 3 kiểu icon khay hệ thống (`Số % + Thanh pin`, `Biểu tượng Pin`, `Vòng tròn Gauge`), tự chọn thiết bị pin thấp nhất hoặc ghim thiết bị yêu thích.
- **1-Click Connect / Disconnect Bluetooth**:
  - WinRT `AudioPlaybackConnection` & Win32 `BluetoothSetServiceState`.
- **Hỗ trợ đa giao thức & Dongle USB 2.4GHz**:
  - **Bluetooth Classic PnP (`DEVPKEY_Bluetooth_Battery`)** + **BLE GATT Battery Service (`0x180F` / `0x2A19`)**.
  - **Logitech Lightspeed / Bolt / Unifying** (HID++ 2.0: `0x1004`, `0x1000`, `0x1001`).
  - **Razer Wireless** (90-byte Feature Report `0x07/0x80` & `0x84`).
  - **SteelSeries Wireless**, **Corsair Slipstream**, **HyperX Wireless**, **ASUS ROG Wireless**, **CompX / Nordic / AULA / VGN / VXE**, **Xenta / Beken Passive HID (`0x1D57`)**, **Keychron / QMK Raw HID (`0xA4`)**, **Generic HID Battery**.
  - **Tay cầm Gamepad**: Xbox Wireless (`Windows.Gaming.Input` / XInput), Sony DualSense & DualShock 4 (USB & BT), Nintendo Switch Pro.
- **Ước lượng thời gian còn lại & Lịch sử sạc (SQLite bundled)**:
  - Biểu đồ Direct2D tương tác (`24H / 7D / 30D` + hover tooltip), theo dõi phiên sạc, xuất CSV.
- **Smart Low-Battery Windows 11 Toast**:
  - Cảnh báo Low (20%), Critical (10%), tùy chọn Full (100%), kèm thanh `<progress>`, nút Snooze & Mute.
- **Desktop Slim Widget & Fullscreen Gaming HUD Overlay (`Ctrl + Alt + B`)**:
  - Thanh pin siêu gọn trên Desktop (ngang/dọc, kéo thả, click-through) và HUD xem pin không làm mất focus game.

---

## Kiến trúc Workspace Rust

```text
Cargo.toml
assets/                   # app.ico & app.manifest (PerMonitorV2 DPI)
crates/
  core/                   # Models, Geometry, Protocols, Aggregator, Alerts, Estimator, SQLite, Settings, i18n + 25 unit tests
  hardware/               # Win32 SetupAPI/HID/Overlapped IO, BT PnP, BLE GATT, 2.4GHz probes, Gamepad, BT toggle
  app/                    # Win32 + Direct2D + DirectWrite UI (5 windows + DeviceEditDialog + Tray + Toast + WinHTTP)
```

---

## Build, Test & Package từ mã nguồn

Yêu cầu **Rust (stable MSVC toolchain)** trên Windows 10/11:

```powershell
# Chạy toàn bộ Unit Tests (25/25 tests)
cargo test --workspace --release

# Chạy ứng dụng
cargo run --release --bin PeripheralHub

# Đóng gói bản Release (tạo dist/PeripheralHub-v2.0.0-win-x64/PeripheralHub.exe và file ZIP)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1 -RegisterShortcut
```

## Giấy phép

Phát hành theo giấy phép [MIT License](LICENSE).
