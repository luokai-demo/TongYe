use super::{Notice, Window};
use anyhow::{Context, Result, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{path::Path, sync::OnceLock};
use tongye_rust::ipc::wide;
use windows_sys::Win32::{
    Foundation::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
static UI: OnceLock<async_channel::Sender<Notice>> = OnceLock::new();
static NEW_BAR: OnceLock<u32> = OnceLock::new();
const CALLBACK: u32 = WM_APP + 112;
pub fn hwnd(w: &Window) -> HWND {
    let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(w).unwrap().as_raw() else {
        unreachable!()
    };
    h.hwnd.get() as _
}
fn tray(h: HWND, operation: u32) -> bool {
    unsafe {
        let mut n = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 11,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: CALLBACK,
            hIcon: LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _),
            ..Default::default()
        };
        let t = wide("同页 Rust");
        n.szTip[..t.len()].copy_from_slice(&t);
        Shell_NotifyIconW(operation, &n) != 0
    }
}
unsafe extern "system" fn hook(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        let send = |v| {
            if let Some(tx) = UI.get() {
                let _ = tx.try_send(Notice::Tray(v));
            }
        };
        if m == WM_SHOWWINDOW
            && let Some(tx) = UI.get()
        {
            let _ = tx.try_send(Notice::Visibility(w != 0));
        }
        if m == CALLBACK {
            match l as u32 {
                WM_LBUTTONUP => send(1),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    let mut cursor = POINT::default();
                    if GetCursorPos(&mut cursor) != 0
                        && let Some(tx) = UI.get()
                    {
                        let _ = tx.try_send(Notice::TrayMenu(cursor.x, cursor.y));
                    }
                }
                _ => {}
            }
            return 0;
        }
        if m == WM_HOTKEY && (w == 201 || w == 202) {
            send(3);
            return 0;
        }
        if Some(&m) == NEW_BAR.get() {
            tray(h, NIM_ADD);
        }
        if m == WM_NCDESTROY {
            tray(h, NIM_DELETE);
            RemoveWindowSubclass(h, Some(hook), 11);
        }
        DefSubclassProc(h, m, w, l)
    }
}
#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(h: HWND, attribute: u32, value: *const u32, bytes: u32) -> i32;
}

pub fn appearance(w: &Window, dark: bool) {
    unsafe {
        // The compositor expects COLORREF (BGR), not the GPUI RGB word.
        let h = hwnd(w);
        DwmSetWindowAttribute(h, 20, &u32::from(dark), 4);
        let border = if dark { 0x42423f } else { 0xd6d3d2 };
        DwmSetWindowAttribute(h, 34, &border, 4);
    }
}

// DWM composites native corners where available. Elsewhere the rectangular
// region only removes the non-client frame. GPUI shades subpixel coverage.
pub fn prepare_frame(w: &Window, popup: bool) {
    let h = hwnd(w);
    unsafe {
        if !popup && DwmSetWindowAttribute(h, 33, &2, 4) >= 0 {
            return;
        }
        w.set_background_appearance(super::WindowBackgroundAppearance::Transparent);
        if SetWindowSubclass(h, Some(frame_hook), 13, usize::from(popup)) != 0 {
            round_frame(h);
        }
    }
}
pub const MAIN_RADIUS: f32 = 24.;
const POPUP_RADIUS: f32 = 16.;

pub fn frame_radius(w: &Window) -> f32 {
    if w.is_maximized() {
        return 0.;
    }
    let mut data = 0;
    if unsafe { GetWindowSubclass(hwnd(w), Some(frame_hook), 13, &mut data) } != 0 {
        if data == 0 { MAIN_RADIUS } else { POPUP_RADIUS }
    } else {
        0.
    }
}

fn round_frame(h: HWND) {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        if IsIconic(h) != 0 {
            return;
        }
        if IsZoomed(h) != 0 {
            SetWindowRgn(h, std::ptr::null_mut(), 1);
            return;
        }
        let mut frame = RECT::default();
        let mut rect = RECT::default();
        let mut offset = POINT::default();
        if GetWindowRect(h, &mut frame) == 0
            || GetClientRect(h, &mut rect) == 0
            || ClientToScreen(h, &mut offset) == 0
            || rect.right <= 0
            || rect.bottom <= 0
        {
            return;
        }
        let x = offset.x - frame.left;
        let y = offset.y - frame.top;
        // The native hit region must enclose the GPU antialiasing fringe.
        let mut popup = 0;
        GetWindowSubclass(h, Some(frame_hook), 13, &mut popup);
        let r = if popup == 0 {
            MAIN_RADIUS
        } else {
            POPUP_RADIUS
        };
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h) as f32;
        let diameter = (2. * (r - 6.) * dpi / 96.).round() as i32;
        let rgn = CreateRoundRectRgn(
            x,
            y,
            x + rect.right + 1,
            y + rect.bottom + 1,
            diameter,
            diameter,
        );
        if !rgn.is_null() && SetWindowRgn(h, rgn, 1) == 0 {
            DeleteObject(rgn);
        }
    }
}
unsafe extern "system" fn frame_hook(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    popup: usize,
) -> LRESULT {
    unsafe {
        if popup == 0 && m == WM_NCHITTEST && IsZoomed(h) == 0 {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let mut r = RECT::default();
            if windows_sys::Win32::Graphics::Gdi::ScreenToClient(h, &mut pt) != 0
                && GetClientRect(h, &mut r) != 0
            {
                let margin = 5 * windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h) as i32 / 96;
                let edge = match (
                    pt.x < margin,
                    pt.x >= r.right - margin,
                    pt.y < margin,
                    pt.y >= r.bottom - margin,
                ) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => 0,
                };
                if edge != 0 {
                    return edge as isize;
                }
            }
        }
        if m == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(frame_hook), 13);
        }
        let result = DefSubclassProc(h, m, w, l);
        if m == WM_SIZE || m == WM_DPICHANGED {
            round_frame(h);
        }
        result
    }
}

pub fn attach(w: &Window, tx: async_channel::Sender<Notice>) -> bool {
    let _ = UI.set(tx);
    let h = hwnd(w);
    unsafe {
        let _ = NEW_BAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        SetWindowSubclass(h, Some(hook), 11, 0) != 0 && tray(h, NIM_ADD)
    }
}
pub fn release_shortcut(w: &Window, id: i32) {
    if id != 0 {
        unsafe {
            UnregisterHotKey(hwnd(w), id);
        }
    }
}
pub fn reserve_shortcut(w: &Window, old: i32, value: &str) -> Result<i32> {
    if value.trim().is_empty() {
        return Ok(0);
    }
    let mut mask = MOD_NOREPEAT;
    let mut key = 0;
    for s in value.to_ascii_uppercase().split('+') {
        match s.trim() {
            "CTRL" => mask |= MOD_CONTROL,
            "SHIFT" => mask |= MOD_SHIFT,
            "ALT" => mask |= MOD_ALT,
            "WIN" => mask |= MOD_WIN,
            v if v.len() == 1 && v.as_bytes()[0].is_ascii_alphanumeric() && key == 0 => {
                key = v.as_bytes()[0] as u32
            }
            _ => anyhow::bail!("请使用 Ctrl+Shift+D 形式的快捷键"),
        }
    }
    ensure!(key != 0 && mask != MOD_NOREPEAT, "请使用组合键");
    let next = if old == 201 { 202 } else { 201 };
    unsafe {
        ensure!(
            RegisterHotKey(hwnd(w), next, mask, key) != 0,
            "快捷键已占用，已保留原设置"
        );
    }
    Ok(next)
}
// HEAP_OPTIMIZE_RESOURCES_INFORMATION consists of two DWORDs (version, flags).
// Ask LFH to release unused pages, leaving live pages and the working set alone.
pub fn release_idle_heap() {
    use windows_sys::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    let info = [1u32, 0u32];
    unsafe {
        HeapSetInformation(
            std::ptr::null_mut(),
            HeapOptimizeResources,
            info.as_ptr().cast(),
            std::mem::size_of_val(&info),
        );
    }
}
// GPUI's Windows zoom() only sends SW_MAXIMIZE. Always request an explicit state.
pub fn maximize(w: &Window, maximized: bool) {
    unsafe {
        ShowWindowAsync(hwnd(w), if maximized { SW_MAXIMIZE } else { SW_RESTORE });
    }
}

pub fn show(w: &Window, yes: bool) {
    unsafe {
        let h = hwnd(w);
        ShowWindow(
            h,
            if !yes {
                SW_HIDE
            } else if IsIconic(h) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        if yes {
            SetForegroundWindow(h);
        }
    }
}
pub fn tray_choice(command: i32) {
    if let Some(tx) = UI.get() {
        let _ = tx.try_send(Notice::Tray(command));
    }
}

pub fn place_tray(w: &Window, x: i32, y: i32, width: i32, height: i32) {
    use windows_sys::Win32::{Graphics::Gdi::*, UI::HiDpi::GetDpiForWindow};
    unsafe {
        let h = hwnd(w);
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            let a = info.rcWork;
            // Move to the target display before reading the popup's DPI and frame.
            SetWindowPos(
                h,
                HWND_TOPMOST,
                a.left,
                a.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let scale = |v: i32| (v * GetDpiForWindow(h) as i32 + 48) / 96;
            let mut outer = RECT::default();
            let mut client = RECT::default();
            let mut origin = POINT::default();
            GetWindowRect(h, &mut outer);
            GetClientRect(h, &mut client);
            ClientToScreen(h, &mut origin);
            let pad = scale(8);
            let cw = scale(width);
            let ch = scale(height);
            let left = (x - cw / 2).clamp(a.left + pad, (a.right - cw - pad).max(a.left + pad));
            let top = if y - ch - pad >= a.top {
                y - ch - pad
            } else {
                y + pad
            };
            let top = top.clamp(a.top + pad, (a.bottom - ch - pad).max(a.top + pad));
            SetWindowPos(
                h,
                HWND_TOPMOST,
                left - origin.x + outer.left,
                top - origin.y + outer.top,
                cw + outer.right - outer.left - client.right,
                ch + outer.bottom - outer.top - client.bottom,
                SWP_NOACTIVATE,
            );
        }
    }
    show(w, true);
}
pub fn visible(w: &Window) -> bool {
    unsafe { IsWindowVisible(hwnd(w)) != 0 }
}
pub fn startup(value: bool, _root: &Path) -> Result<()> {
    use winreg::{RegKey, enums::*};
    let exe = std::env::current_exe()?;
    let exe = if let Some(base) = _root
        .parent()
        .filter(|base| base.join("current.json").is_file())
    {
        let public = tongye_rust::release::trust()?;
        ensure!(
            tongye_rust::release::executable(base, &public, 0)? == exe,
            "安装入口无效"
        );
        base.join(tongye_rust::release::ENTRIES[0])
    } else {
        exe
    };
    ensure!(
        !std::env::args().any(|s| s.starts_with("--profile=")),
        "测试资料不登记登录启动"
    );
    let (reg, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    let line = format!("\"{}\" --background", exe.to_str().context("路径无效")?);
    if value {
        reg.set_value("TongyeRust", &line)?;
    } else if reg
        .get_value::<String, _>("TongyeRust")
        .is_ok_and(|v| v == line)
    {
        reg.delete_value("TongyeRust")?;
    }
    Ok(())
}
pub fn position(w: &Window, x: i32, y: i32, width: i32, height: i32, pin: bool) {
    unsafe {
        let h = hwnd(w);
        SetWindowPos(
            h,
            if pin { HWND_TOPMOST } else { HWND_NOTOPMOST },
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
        // During an entity update GPUI can defer reentrant Windows messages.
        let mut rect = RECT::default();
        if GetClientRect(h, &mut rect) != 0 {
            PostMessageW(
                h,
                WM_SIZE,
                SIZE_RESTORED as usize,
                ((rect.bottom << 16) | rect.right) as isize,
            );
        }
    }
}

// Use client coordinates so the invisible border never leaves a gap along a screen edge.
pub fn dock(w: &Window, edge: bool) -> Option<(i8, serde_json::Value)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON as i32) < 0 {
            return None;
        }
        let h = hwnd(w);
        let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut r = RECT::default();
        let mut c = RECT::default();
        let mut o = POINT::default();
        if GetMonitorInfoW(monitor, &mut info) == 0
            || GetWindowRect(h, &mut r) == 0
            || GetClientRect(h, &mut c) == 0
            || ClientToScreen(h, &mut o) == 0
        {
            return None;
        }
        let a = info.rcWork;
        let right = (a.right - c.right).max(a.left);
        let bottom = (a.bottom - c.bottom).max(a.top);
        let mut x = o.x.clamp(a.left, right);
        let mut y = o.y.clamp(a.top, bottom);
        let mut side = 0;
        if edge {
            let left = x - a.left;
            let top = y - a.top;
            let dist = right - x;
            if top <= left.min(dist) {
                y = a.top;
            } else if left <= dist {
                x = a.left;
                side = -1;
            } else {
                x = right;
                side = 1;
            }
        }
        x += r.left - o.x;
        y += r.top - o.y;
        if x != r.left || y != r.top {
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
        Some((
            side,
            serde_json::json!({"x":x,"y":y,"width":r.right-r.left,"height":r.bottom-r.top}),
        ))
    }
}

// GPUI keeps the drag object on App. Transfer capture only between these two
// registered windows on the same UI thread, never to an external HWND.
thread_local! {
    static BOARD:std::cell::Cell<HWND>=const{std::cell::Cell::new(std::ptr::null_mut())};
    static ISLAND:std::cell::Cell<HWND>=const{std::cell::Cell::new(std::ptr::null_mut())};
    static CARD:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
pub fn dragging(value: bool) {
    CARD.set(value);
}
pub fn register_drag_window(w: &Window, island: bool) {
    let h = hwnd(w);
    unsafe {
        if SetWindowSubclass(h, Some(drag_route), 12, 0) != 0 {
            if island { ISLAND.set(h) } else { BOARD.set(h) }
        }
    }
}
unsafe extern "system" fn drag_route(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    unsafe {
        if m == WM_NCDESTROY {
            if ISLAND.get() == h {
                ISLAND.set(std::ptr::null_mut());
            }
            if BOARD.get() == h {
                BOARD.set(std::ptr::null_mut());
            }
            RemoveWindowSubclass(h, Some(drag_route), 12);
        }
        if matches!(m, WM_CANCELMODE | WM_LBUTTONUP | WM_LBUTTONDOWN) {
            dragging(false);
        }
        if m == WM_MOUSEMOVE && w & 1 != 0 && CARD.get() && GetCapture() == h {
            let target = if h == BOARD.get() {
                ISLAND.get()
            } else {
                BOARD.get()
            };
            let mut pos = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            if !target.is_null()
                && ClientToScreen(h, &mut pos) != 0
                && WindowFromPoint(pos) == target
                && ScreenToClient(target, &mut pos) != 0
            {
                let p = ((pos.y as u16 as usize) << 16) | pos.x as u16 as usize;
                SetCapture(target);
                if GetCapture() == target {
                    DefSubclassProc(h, WM_MOUSEMOVE, w, 0xfc00fc00u32 as isize);
                    return SendMessageW(target, WM_MOUSEMOVE, w, p as isize);
                }
            }
        }
        DefSubclassProc(h, m, w, l)
    }
}
