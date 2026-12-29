use crate::native::{dwm, shell_pos, theme::ThemePalette, to_wide_null, wide_to_string};
use crate::render::d2d::{D2DContext, HwndD2DSurface};
use crate::render::ui_kit::{self, UiRect};
use peripheral_hub_core::*;
use std::cell::RefCell;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, InvalidateRect, SetBkColor, SetTextColor, ValidateRect, HBRUSH,
    HDC,
};
use windows::Win32::Foundation::COLORREF;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct DeviceEditResult {
    pub custom_name: Option<String>,
    pub custom_kind: Option<DeviceKind>,
    pub notifications_enabled: bool,
    pub is_hidden: bool,
    pub custom_low: Option<i32>,
    pub custom_critical: Option<i32>,
    pub clear_custom_thresholds: bool,
}

struct EditDialogState {
    d2d: *const D2DContext,
    surface: HwndD2DSurface,
    pal: ThemePalette,
    vi: bool,
    scale: f64,
    edit_bg_brush: HBRUSH,
    selected_kind: DeviceKind,
    notif_enabled: bool,
    is_hidden: bool,
    use_custom: bool,
    low_val: i32,
    crit_val: i32,
    dragging_slider: Option<u8>, // 1=low, 2=crit
    saved: bool,
    done: bool,
    hits: Vec<(UiRect, u32)>,
}

thread_local! {
    static DLG_STATE: RefCell<Option<EditDialogState>> = const { RefCell::new(None) };
}

pub fn show_device_edit_dialog(
    owner: HWND,
    device: &PeripheralDevice,
    pal: ThemePalette,
    backdrop: BackdropPreference,
    vi: bool,
    d2d: &D2DContext,
) -> Option<DeviceEditResult> {
    let h_inst = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let cls = to_wide_null("PeripheralHubEditDialog");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(edit_wnd_proc),
        hInstance: h_inst.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: PCWSTR(cls.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let scale = shell_pos::get_cursor_monitor_scale();
    let has_custom = device.custom_low_threshold.is_some() || device.custom_critical_threshold.is_some();
    let w_dips = 400.0;
    let h_dips = 420.0;
    let w_px = (w_dips * scale).round() as i32;
    let h_px = (h_dips * scale).round() as i32;

    let mut owner_rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(owner, &mut owner_rc);
    }
    let x_px = owner_rc.left + ((owner_rc.right - owner_rc.left) - w_px) / 2;
    let y_px = owner_rc.top + ((owner_rc.bottom - owner_rc.top) - h_px) / 2;

    let title = to_wide_null(if vi { "Tùy chỉnh thiết bị" } else { "Customize Device" });
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            PCWSTR(cls.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            x_px.max(40),
            y_px.max(40),
            w_px,
            h_px,
            owner,
            None,
            h_inst,
            None,
        )
        .unwrap_or_default()
    };
    if hwnd.0.is_null() {
        return None;
    }

    let edit_cls = to_wide_null("EDIT");
    let init_name = to_wide_null(device.custom_name.as_deref().unwrap_or(""));
    let edit_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            PCWSTR(edit_cls.as_ptr()),
            PCWSTR(init_name.as_ptr()),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            (20.0 * scale) as i32,
            (46.0 * scale) as i32,
            (344.0 * scale) as i32,
            (28.0 * scale) as i32,
            hwnd,
            None,
            h_inst,
            None,
        )
        .unwrap_or_default()
    };

    let edit_bg_brush = unsafe {
        CreateSolidBrush(COLORREF(if pal.is_dark { 0x002D2D2D } else { 0x00FFFFFF }))
    };

    DLG_STATE.with(|cell| {
        *cell.borrow_mut() = Some(EditDialogState {
            d2d: d2d as *const D2DContext,
            surface: HwndD2DSurface::new(),
            pal,
            vi,
            scale,
            edit_bg_brush,
            selected_kind: device.effective_kind(),
            notif_enabled: device.notifications_enabled,
            is_hidden: device.is_hidden,
            use_custom: has_custom,
            low_val: device.custom_low_threshold.unwrap_or(20).clamp(10, 40),
            crit_val: device.custom_critical_threshold.unwrap_or(10).clamp(5, 20),
            dragging_slider: None,
            saved: false,
            done: false,
            hits: Vec::new(),
        });
    });

    dwm::apply_fluent_backdrop(hwnd, pal.is_dark, backdrop, false);
    unsafe {
        let _ = EnableWindow(owner, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = InvalidateRect(hwnd, None, false);
    }

    // Nested modal message loop
    let mut msg = MSG::default();
    loop {
        let done = DLG_STATE.with(|c| c.borrow().as_ref().map(|s| s.done).unwrap_or(true));
        if done {
            break;
        }
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let mut name_buf = [0u16; 256];
    let nlen = unsafe { GetWindowTextW(edit_hwnd, &mut name_buf) } as usize;
    let entered_name = wide_to_string(&name_buf[..nlen]);

    unsafe {
        let _ = EnableWindow(owner, true);
        let _ = SetForegroundWindow(owner);
        let _ = DestroyWindow(hwnd);
    }

    let final_state = DLG_STATE.with(|c| c.borrow_mut().take())?;
    unsafe {
        if !final_state.edit_bg_brush.0.is_null() {
            let _ = DeleteObject(final_state.edit_bg_brush);
        }
    }
    if !final_state.saved {
        return None;
    }

    let trimmed = entered_name.trim();
    let crit = final_state.crit_val.min(final_state.low_val);
    Some(DeviceEditResult {
        custom_name: if trimmed.is_empty() { None } else { Some(trimmed.to_string()) },
        custom_kind: Some(final_state.selected_kind),
        notifications_enabled: final_state.notif_enabled,
        is_hidden: final_state.is_hidden,
        custom_low: if final_state.use_custom { Some(final_state.low_val) } else { None },
        custom_critical: if final_state.use_custom { Some(crit) } else { None },
        clear_custom_thresholds: !final_state.use_custom,
    })
}

fn kind_label(kind: DeviceKind, vi: bool) -> &'static str {
    match (kind, vi) {
        (DeviceKind::Mouse, true) => "Chuột (Mouse)",
        (DeviceKind::Mouse, false) => "Mouse",
        (DeviceKind::Keyboard, true) => "Bàn phím (Keyboard)",
        (DeviceKind::Keyboard, false) => "Keyboard",
        (DeviceKind::Headset, true) => "Tai nghe chụp tai (Headset)",
        (DeviceKind::Headset, false) => "Headset",
        (DeviceKind::Earbuds, true) => "Tai nghe nhét tai (Earbuds)",
        (DeviceKind::Earbuds, false) => "Earbuds",
        (DeviceKind::Gamepad, true) => "Tay cầm (Gamepad)",
        (DeviceKind::Gamepad, false) => "Gamepad",
        (DeviceKind::Stylus, true) => "Bút cảm ứng (Stylus)",
        (DeviceKind::Stylus, false) => "Stylus",
        (DeviceKind::Speaker, true) => "Loa (Speaker)",
        (DeviceKind::Speaker, false) => "Speaker",
        (DeviceKind::Phone, true) => "Điện thoại (Phone)",
        (DeviceKind::Phone, false) => "Phone",
        (DeviceKind::Generic, true) => "Khác (Generic)",
        (DeviceKind::Generic, false) => "Generic Peripheral",
    }
}

const ALL_KINDS: &[DeviceKind] = &[
    DeviceKind::Mouse,
    DeviceKind::Keyboard,
    DeviceKind::Headset,
    DeviceKind::Earbuds,
    DeviceKind::Gamepad,
    DeviceKind::Stylus,
    DeviceKind::Speaker,
    DeviceKind::Phone,
    DeviceKind::Generic,
];

unsafe extern "system" fn edit_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let brush_opt = DLG_STATE.with(|c| {
                c.borrow().as_ref().map(|s| (s.pal.is_dark, s.edit_bg_brush))
            });
            if let Some((is_dark, brush)) = brush_opt {
                SetTextColor(hdc, COLORREF(if is_dark { 0x00FFFFFF } else { 0x00181818 }));
                SetBkColor(hdc, COLORREF(if is_dark { 0x002D2D2D } else { 0x00FFFFFF }));
                return LRESULT(brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            DLG_STATE.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    s.done = true;
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            DLG_STATE.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let w_px = (rc.right - rc.left).max(1) as u32;
                    let h_px = (rc.bottom - rc.top).max(1) as u32;
                    let d2d = &*s.d2d;
                    let pal = s.pal;
                    let vi = s.vi;
                    let sel_kind = s.selected_kind;
                    let notif = s.notif_enabled;
                    let hidden = s.is_hidden;
                    let use_cust = s.use_custom;
                    let low = s.low_val;
                    let crit = s.crit_val.min(low);
                    let mut hits = Vec::new();

                    s.surface.draw(d2d, hwnd, w_px, h_px, s.scale, pal.app_solid_surface, |rt, w, h| {
                        let lbl = if vi { "Tên hiển thị (để trống = tên gốc)" } else { "Display name (empty = native)" };
                        ui_kit::draw_text(rt, d2d, lbl, UiRect::new(20.0, 20.0, w - 40.0, 20.0), 12.0, true, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);

                        let ik = if vi { "Biểu tượng thiết bị" } else { "Device icon" };
                        ui_kit::draw_text(rt, d2d, ik, UiRect::new(20.0, 88.0, w - 40.0, 20.0), 12.0, true, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        let combo_rc = UiRect::new(20.0, 112.0, w - 40.0, 32.0);
                        ui_kit::draw_combo_box(rt, d2d, combo_rc, kind_label(sel_kind, vi), &pal, false);
                        hits.push((combo_rc, 1));

                        let n_txt = if vi { "Bật cảnh báo pin yếu cho thiết bị" } else { "Enable low-battery alerts" };
                        ui_kit::draw_text(rt, d2d, n_txt, UiRect::new(20.0, 158.0, w - 90.0, 28.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        let n_rc = UiRect::new(w - 60.0, 158.0, 40.0, 28.0);
                        ui_kit::draw_toggle_switch(rt, n_rc, notif, &pal);
                        hits.push((n_rc, 2));

                        let c_txt = if vi { "Ngưỡng cảnh báo pin riêng" } else { "Custom alert thresholds" };
                        ui_kit::draw_text(rt, d2d, c_txt, UiRect::new(20.0, 192.0, w - 90.0, 28.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        let c_rc = UiRect::new(w - 60.0, 192.0, 40.0, 28.0);
                        ui_kit::draw_toggle_switch(rt, c_rc, use_cust, &pal);
                        hits.push((c_rc, 3));

                        if use_cust {
                            let l_lbl = if vi { format!("Pin yếu: {}%", low) } else { format!("Low: {}%", low) };
                            ui_kit::draw_text(rt, d2d, &l_lbl, UiRect::new(20.0, 224.0, 120.0, 22.0), 11.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                            let sl1 = UiRect::new(140.0, 224.0, w - 160.0, 22.0);
                            ui_kit::draw_slider(rt, sl1, low as f32, 10.0, 40.0, &pal);
                            hits.push((sl1, 10));

                            let cr_lbl = if vi { format!("Cực yếu: {}%", crit) } else { format!("Critical: {}%", crit) };
                            ui_kit::draw_text(rt, d2d, &cr_lbl, UiRect::new(20.0, 252.0, 120.0, 22.0), 11.5, false, pal.text_secondary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                            let sl2 = UiRect::new(140.0, 252.0, w - 160.0, 22.0);
                            ui_kit::draw_slider(rt, sl2, crit as f32, 5.0, 20.0, &pal);
                            hits.push((sl2, 11));
                        }

                        let h_txt = if vi { "Ẩn khỏi Quick Flyout & Khay" } else { "Hide from Flyout & Tray" };
                        ui_kit::draw_text(rt, d2d, h_txt, UiRect::new(20.0, 286.0, w - 90.0, 28.0), 12.0, false, pal.text_primary, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false);
                        let h_rc = UiRect::new(w - 60.0, 286.0, 40.0, 28.0);
                        ui_kit::draw_toggle_switch(rt, h_rc, hidden, &pal);
                        hits.push((h_rc, 4));

                        let cancel_rc = UiRect::new(w - 190.0, h - 46.0, 80.0, 30.0);
                        let save_rc = UiRect::new(w - 100.0, h - 46.0, 80.0, 30.0);
                        ui_kit::draw_button(rt, d2d, cancel_rc, if vi { "Hủy" } else { "Cancel" }, &pal, false, false);
                        ui_kit::draw_button(rt, d2d, save_rc, if vi { "Lưu" } else { "Save" }, &pal, true, false);
                        hits.push((cancel_rc, 20));
                        hits.push((save_rc, 21));
                    });
                    s.hits = hits;
                }
            });
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut open_kind_menu = false;
            let mut cur_kind = DeviceKind::Generic;
            let mut vi = false;

            DLG_STATE.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    let x = x_px / s.scale as f32;
                    let y = y_px / s.scale as f32;
                    if let Some((rc, id)) = s.hits.iter().copied().find(|(r, _)| r.contains(x, y)) {
                        match id {
                            1 => {
                                open_kind_menu = true;
                                cur_kind = s.selected_kind;
                                vi = s.vi;
                            }
                            2 => s.notif_enabled = !s.notif_enabled,
                            3 => s.use_custom = !s.use_custom,
                            4 => s.is_hidden = !s.is_hidden,
                            10 => {
                                s.dragging_slider = Some(1);
                                let f = ((x - rc.x - 8.0) / (rc.w - 16.0).max(1.0)).clamp(0.0, 1.0);
                                s.low_val = (10.0 + f * 30.0).round() as i32;
                            }
                            11 => {
                                s.dragging_slider = Some(2);
                                let f = ((x - rc.x - 8.0) / (rc.w - 16.0).max(1.0)).clamp(0.0, 1.0);
                                s.crit_val = (5.0 + f * 15.0).round() as i32;
                            }
                            20 => s.done = true,
                            21 => {
                                s.saved = true;
                                s.done = true;
                            }
                            _ => {}
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            });

            if open_kind_menu {
                if let Ok(menu) = CreatePopupMenu() {
                    for (i, &k) in ALL_KINDS.iter().enumerate() {
                        let lbl = to_wide_null(kind_label(k, vi));
                        let flags = MF_STRING | if k == cur_kind { MF_CHECKED } else { MF_UNCHECKED };
                        let _ = AppendMenuW(menu, flags, i + 1, PCWSTR(lbl.as_ptr()));
                    }
                    let mut pt = windows::Win32::Foundation::POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let cmd = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_LEFTALIGN).0, pt.x, pt.y, hwnd, None).0 as usize;
                    let _ = DestroyMenu(menu);
                    if cmd >= 1 && cmd <= ALL_KINDS.len() {
                        DLG_STATE.with(|c| {
                            if let Some(s) = c.borrow_mut().as_mut() {
                                s.selected_kind = ALL_KINDS[cmd - 1];
                            }
                        });
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            DLG_STATE.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    s.dragging_slider = None;
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            DLG_STATE.with(|c| {
                if let Some(s) = c.borrow_mut().as_mut() {
                    if let Some(sl) = s.dragging_slider {
                        let x = x_px / s.scale as f32;
                        let target_id = if sl == 1 { 10 } else { 11 };
                        if let Some((rc, _)) = s.hits.iter().find(|(_, id)| *id == target_id) {
                            let f = ((x - rc.x - 8.0) / (rc.w - 16.0).max(1.0)).clamp(0.0, 1.0);
                            if sl == 1 {
                                s.low_val = (10.0 + f * 30.0).round() as i32;
                            } else {
                                s.crit_val = (5.0 + f * 15.0).round() as i32;
                            }
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
