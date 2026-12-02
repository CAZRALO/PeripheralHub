# Peripheral Battery & Device Hub v1.0.1

> **Gỡ bỏ hết bloatware của hãng — 1 bảng điều khiển chuẩn Windows 11 (~28 MB) để quản lý pin & kết nối mọi thiết bị ngoại vi.**
>
> *Replace heavy OEM suites (G Hub, Synapse, Armoury Crate, SteelSeries GG, NGENUITY) with one lightweight native Windows 11 Fluent control center.*

---

## Điểm mới trong phiên bản v1.0.1

- **Taskbar Battery Bar & Tương thích Widget / Shell**:
  - Sửa triệt để lỗi cắt xén góc phải (`SizeChanged` layout sync) và lỗi kích hoạt focus `WS_EX_NOACTIVATE` — bấm trái mở **Quick Flyout** neo sát ngay vị trí pill trên Taskbar, nhấp đúp mở **Device Hub**, bấm phải mở menu song ngữ (kèm submenu **Kết nối nhanh Bluetooth** 1-click).
  - **Tự động né Widget trên thanh Taskbar**: Phát hiện vùng chiếm dụng của `MusicBar`, `TrafficMonitor`, `Yasb`, widget của **Seelen UI** / **Windhawk** và nút mũi tên chevron Windows 11 để tự dịch vị trí sang trái, không bị đè chéo.
  - Hỗ trợ **Windows Auto-Hide Taskbar** (`ABM_GETSTATE`) và cho phép **`Shift + Kéo thả`** để tinh chỉnh vị trí ngang ngay trên Taskbar.
  - 3 kiểu hiển thị gọn gàng (`Icon + Tên gọn + %`, `Icon + %`, `Chỉ Icon + Thanh pin`) cùng bộ lọc thông minh ẩn thiết bị chưa báo `%` pin khi đã có thiết bị báo pin thực.
- **Nhận diện Thiết bị Thông minh & Gộp Dual-Mode / Tri-Mode**:
  - Danh mục **35+ đầu thu USB `VID:PID`** phổ biến, bộ chuẩn hóa tên sạch & rút gọn thông minh trên Taskbar (ví dụ `AULA SC650` → `SC650`, `UGREEN HiTune Max5c` → `Max5c`).
  - Suy luận chéo tên thiết bị 2.4GHz từ hồ sơ Bluetooth đã ghép đôi, và tự động **gộp bản sao BLE ngoại tuyến** vào thiết bị 2.4GHz đang hoạt động thành 1 thẻ duy nhất kèm huy hiệu **`Dual-Mode`**.
- **Mở rộng Giao thức USB 2.4GHz & Khôi phục sau Sleep**:
  - Thêm bộ lắng nghe thụ động HID (`03-8E-40-01-XX`) cho đầu thu **Beken / CompX / LXDDZ / AULA SC650 (`VID 0x1D57`)**, đồng thời chặn báo nhầm `0%` trên các dongle OEM (`05AC:024F`).
  - Hỗ trợ mới **HyperX Wireless** (`0x0951` / `0x03F0`), **ASUS ROG Wireless** (`0x0B05`), và **CompX / Nordic / VGN / VXE / ATK / Darmoshark / AJAZZ** (`0x3554` / `0x248A`).
  - Lắng nghe `SystemEvents.PowerModeChanged` (`Resume`) để tự reset USB HID listener sau khi máy thức dậy từ Sleep/Hibernate, kèm cache pin gần nhất từ SQLite (khôi phục ngay trong 4 giờ nếu chuột 2.4GHz chưa gửi gói mới).
- **Tối ưu Hiệu năng, Độ mượt & Bộ nhớ (~47 MB RAM)**:
  - Cache `HidTransport` (800ms), cache bố cục Taskbar (2.5s), cache dự báo pin SQLite (5 phút), dùng `BluetoothCacheMode.Cached` chống giật con trỏ chuột BLE khi quét.
  - Render-signature diffing trên toàn bộ cửa sổ UI, hoạt ảnh chuyển trang mượt 120ms, đóng băng `Brush` tĩnh và tự động thu gọn Working Set khi nhàn rỗi.
- **Nâng cấp Giao diện Hub, Biểu đồ, Thông báo & Cập nhật**:
  - **4 thẻ thống kê nhanh (Overview KPI)**, ô **Tìm kiếm nhanh** thiết bị theo tên/giao thức và banner trạng thái kết nối Bluetooth ngay trong Hub.
  - **Ngưỡng cảnh báo pin riêng theo từng thiết bị** (`DeviceEditDialog`) với thanh kéo Pin yếu / Cực yếu độc lập.
  - Windows 11 Toast hiển thị thêm **thanh tiến trình pin trực quan (`<progress>`)**, kết hợp nút Snooze & Mute.
  - **Biểu đồ lịch sử** hiển thị điểm đo (`Markers`), vùng `Min / Max` và điện áp `mV`; **Nâng cấp Widget Desktop & Gaming Overlay HUD** (`F5` quét lại trong Flyout, chống nhấp nháy khi nhấn `Ctrl + Alt + B`).
  - Thẻ **Dữ liệu, Bảo trì & Cập nhật**: Kiểm tra bản phát hành mới trực tiếp từ GitHub Releases, xóa lịch sử pin, khôi phục cài đặt mặc định.

---

## Tính năng nền tảng (từ v1.0.0)

### 1. Giao diện Fluent Design chuẩn Windows 11
- **Đồng bộ hệ thống tự động**: Tự động đổi theme **Sáng / Tối** và màu nhấn (**Accent Color**) theo cài đặt Windows 11 theo thời gian thực.
- **Vật liệu cửa sổ gốc Windows 11**: Hiệu ứng **Acrylic** cho Quick Settings Flyout và **Mica** + thanh tiêu đề gốc cho cửa sổ Hub chính.
- **Song ngữ Tiếng Việt / English**: Tự nhận diện ngôn ngữ hệ thống hoặc chuyển đổi trực tiếp không cần khởi động lại.

### 2. Gắn lên Taskbar & Quick Settings Flyout
- **Taskbar Battery Bar (Gắn trực tiếp lên thanh Taskbar)**: Hiển thị icon thiết bị + `%` pin đổi màu (Xanh / Vàng / Đỏ / Đang sạc) ngay cạnh khay hệ thống với 3 chế độ vị trí:
  - `Trực tiếp trên thanh Taskbar` (`OnTaskbar`) — tự giữ Z-order nổi trên `Shell_TrayWnd` bằng `SetWinEventHook` + `HWND_TOPMOST`, tự ẩn khi chạy app/game toàn màn hình.
  - `Sát mép trên/dưới Taskbar` (`AboveTaskbarEdge`) — luôn nhìn thấy, miễn nhiễm hoàn toàn với việc thanh Taskbar che.
  - `Kéo thả tự do` (`FreeDrag`) — kéo thả tùy ý lên thanh bar của **Seelen UI** hoặc **Windhawk**.
- **Native Fluent Quick Flyout**: Bấm icon System Tray hoặc Taskbar Battery Bar để bật bảng nổi bo góc chuẩn Quick Settings Windows 11.
- **Dynamic System Tray Icon**: 3 kiểu hiển thị (`Số % + Thanh pin`, `Biểu tượng Pin`, `Vòng tròn Gauge`), tự chọn thiết bị pin thấp nhất hoặc ghim 1 thiết bị yêu thích, tự đổi độ tương phản sáng/tối theo Taskbar.
- **1-Click Ghim ứng dụng lên Taskbar**: Tự đăng ký `AppUserModelID` (`PeripheralHub.App`) và tạo shortcut Start Menu kèm JumpList để chuột phải **Pin to taskbar** nhanh chóng.

### 3. Hỗ trợ đa giao thức phần cứng (Bluetooth + Dongle 2.4GHz + Tay cầm)
- **Bluetooth Classic PnP** (`DEVPKEY_Bluetooth_Battery`) & **BLE GATT Battery Service** (`0x180F` / `0x2A19`).
- **Đầu thu USB 2.4GHz**:
  - **Logitech Lightspeed / Bolt / Unifying** (HID++ 2.0: `0x1004` Unified Battery, `0x1000` Battery Status, `0x1001` Voltage curve, hỗ trợ slot receiver `0x01..0x06` và trực tiếp `0xFF`).
  - **Razer Wireless** (90-byte Feature Report `0x07/0x80` & `0x84` với XOR checksum cho Viper, DeathAdder, Basilisk, Orochi, Cobra, BlackWidow, BlackShark...).
  - **SteelSeries Wireless** (Arctis Nova / Legacy, Aerox / Prime Wireless).
  - **Corsair Slipstream** & **Keychron / QMK Raw HID (`0xA4`)** & **Generic HID Battery (`0x0006/0x0020`, `0x0085/0x0066`)**.
- **Tay cầm Gamepad**: Xbox Wireless / Bluetooth (`Windows.Gaming.Input` + `XInput`), Sony DualSense & DualShock 4 (USB & Bluetooth), Nintendo Switch Pro.

### 4. Kết nối 1-Click, Ước lượng thời gian dùng, Cảnh báo & Gaming HUD
- **1-Click Connect / Disconnect Bluetooth**: Kết nối hoặc ngắt kết nối tai nghe, tay cầm Bluetooth ngay trên card bằng WinRT `AudioPlaybackConnection` & Win32 `BluetoothSetServiceState` mà không cần mở Windows Settings.
- **Lịch sử & Dự báo pin (SQLite)**: Lưu lịch sử cục bộ tại `%LocalAppData%\PeripheralHub\history.db`, biểu đồ tương tác 24H / 7D / 30D, theo dõi phiên sạc, xuất CSV, và thuật toán ước lượng giờ dùng còn lại (khử nhiễu cho tai nghe báo pin theo bước nhảy 10%/20%).
- **Smart Low-Battery Windows 11 Toast**: Cảnh báo ngưỡng Low (20%) & Critical (10%) và tùy chọn báo đầy 100%, kèm nút **Nhắc lại sau 30 phút (Snooze)** và **Tắt báo thiết bị này** ngay trên thông báo Windows 11 (tôn trọng Focus Assist).
- **Desktop Slim Widget & Gaming HUD Overlay**: Thanh pin nổi trên Desktop (ngang/dọc, khóa click-through) và phím tắt toàn cục (`Ctrl + Alt + B` mặc định) hiện HUD xem pin khi chơi game toàn màn hình mà không làm mất focus.

---

## Tương thích Seelen UI & Windhawk
- Mọi cửa sổ nổi (`FlyoutWindow`, `TaskbarBatteryBarWindow`, `DesktopWidgetWindow`, `GamingOverlayWindow`) sử dụng cờ `WS_EX_TOOLWINDOW` nên Trình quản lý cửa sổ (Tiling WM) của **Seelen UI** không ép chia khung.
- Hỗ trợ lắng nghe `TaskbarCreated` để tự khôi phục icon khay khi Explorer / Seelen UI / Windhawk khởi động lại.
- Bộ định vị thông minh hỗ trợ Taskbar dưới, trên (**Seelen UI FancyToolbar / Windhawk Taskbar on Top**), và dọc trái/phải (**Windhawk Vertical Taskbar**).

---

## Hướng dẫn cài đặt & sử dụng nhanh
1. Tải file `PeripheralHub-v1.0.1-win-x64.zip` bên dưới và giải nén vào thư mục tùy chọn (ví dụ `C:\Tools\PeripheralHub`).
2. Yêu cầu hệ thống: **Windows 10/11 (x64)** đã cài **.NET 10 Desktop Runtime (`Microsoft.WindowsDesktop.App 10.x`)**.
3. Chạy `PeripheralHub.exe`. Nếu chưa có thiết bị không dây nào đang bật, có thể vào **Cài đặt & Shell → Bật Chế độ Demo** để trải nghiệm ngay toàn bộ tính năng.
