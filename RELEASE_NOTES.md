# Peripheral Battery & Device Hub v2.0.0 (Pure Rust Native)

> **Tái cấu trúc toàn bộ từ C# / WPF (.NET 10) sang Rust Native (`Win32 + Direct2D + DirectWrite + WinRT`).**
> 1 file `PeripheralHub.exe` duy nhất (**1.80 MB**, ZIP **0.99 MB**), **không cần cài .NET Runtime**, giữ nguyên 100% tính năng và tương thích ngược `settings.json` / `history.db`.

---

## Cải thiện đo được thực tế (C# v1.0.1 → Rust v2.0.0)

| Chỉ số | C# WPF / .NET 10 (`v1.0.1`) | Rust Native (`v2.0.0`) | Mức giảm |
| :--- | :--- | :--- | :--- |
| **Dung lượng thư mục dist** | 28.2 MB (+ .NET 10 Runtime ~150+ MB) | **1.80 MB** (`PeripheralHub.exe` độc lập) | **~15.7x nhỏ hơn** (không cần runtime) |
| **Dung lượng ZIP phát hành** | 7.73 MB | **0.99 MB** | **~7.8x nhỏ hơn** |
| **RAM Working Set (sau trim)** | 16.05 MB | **1.01 MB** | **~15.9x thấp hơn** |
| **RAM Private Commit** | 149.95 MB | **36.39 MB** | **~4.1x thấp hơn** |

---

## Thay đổi chính trong v2.0.0

- **Kiến trúc Rust Workspace 3 crate**:
  - `crates/core`: Domain models (serde `PascalCase` + tương thích `Enable24GHzHidScan`), geometry, i18n EN/VI, toàn bộ giao thức HID (Logitech HID++, Razer 90B, SteelSeries, Corsair, HyperX, ASUS ROG, CompX/Nordic, Xenta/Beken passive, Keychron/QMK, Gamepad DualSense/DS4/Switch Pro), aggregator, alert evaluation, battery estimator, JSON settings store và SQLite repository (`rusqlite` bundled).
  - `crates/hardware`: Win32 `SetupAPI` / `HID` overlapped I/O, BT PnP, BLE GATT (có timeout), 2.4GHz USB dongle probes + passive listener thread, `Windows.Gaming.Input` / `XInput` gamepad, 1-click BT toggle (`AudioPlaybackConnection` + `BluetoothSetServiceState`).
  - `crates/app`: Pure Win32 + Direct2D + DirectWrite UI với `HwndD2DSurface` tự giải phóng render target khi ẩn cửa sổ, dark-mode `EDIT` control (`WM_CTLCOLOREDIT`), Mica/Acrylic/Dark/Round DWM, `ITaskbarList3`, Taskbar Battery Bar + `SetWinEventHook`, Quick Flyout, Desktop Widget, Gaming HUD Overlay, Main Hub (5 trang + biểu đồ lịch sử tương tác + xuất CSV), Device Edit Dialog, WinRT Adaptive Toast + balloon fallback, WinHTTP GitHub update check, Single-Instance Mutex + Named Pipe IPC, và Start Menu shortcut (`AppUserModelID`).
- **Tối ưu build Release**: `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`.
- **Kiểm chứng**:
  - `25/25` unit tests (`crates/core/tests/*.rs`) pass 100% ở chế độ release, `0` warnings.
  - `--smoke-test` xác nhận đầy đủ 5 cửa sổ UI, không có `crash.log`, nhận diện đúng 9 thiết bị thực tế trên máy.
