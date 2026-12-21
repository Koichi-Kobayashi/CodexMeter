// SPDX-License-Identifier: MIT

use crate::{Meter, settings::Config};
use slint::ComponentHandle;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY: u32 = WM_APP + 314;
thread_local! {
 static METER:std::cell::RefCell<Option<slint::Weak<Meter>>>=const{std::cell::RefCell::new(None)};
 static RESTART: u32=unsafe{RegisterWindowMessageW(windows_sys::w!("TaskbarCreated"))};
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn unique() -> bool {
    unsafe {
        let h = CreateMutexW(null(), 0, windows_sys::w!("Local\\CodexMeter.1"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        if exists {
            let wnd = FindWindowW(null(), windows_sys::w!("Codex Meter"));
            if !wnd.is_null() {
                PostMessageW(wnd, TRAY, 0, WM_LBUTTONDBLCLK as isize);
            }
        }
        !h.is_null() && !exists
    }
}
pub fn hwnd(ui: &impl ComponentHandle) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let wh = ui.window().window_handle();
    match wh.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as HWND),
        _ => unreachable!(),
    }
}
fn app_icon_handle() -> HICON {
    // Resource 1 is the shared application icon embedded by winresource.
    unsafe { LoadIconW(GetModuleHandleW(null()), 1usize as _) }
}

/// Windows moves the frameless panel using the normal non-client drag loop.
/// Scale to the actual client width so mixed monitor DPI and Slint overrides work.
unsafe extern "system" fn panel_proc(
    h: HWND,
    msg: u32,
    w: usize,
    l: isize,
    id: usize,
    width_dip: usize,
) -> isize {
    unsafe {
        if msg == WM_NCHITTEST {
            let mut pt = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            let mut client = RECT::default();
            // PanelWindow の右端 98 DIP は操作ボタンと余白に残す。
            let width = width_dip as i32;
            if width > 98
                && ScreenToClient(h, &mut pt) != 0
                && GetClientRect(h, &mut client) != 0
                && (0..client.right * (width - 98) / width).contains(&pt.x)
                && (0..client.right * 58 / width).contains(&pt.y)
            {
                return HTCAPTION as isize;
            }
        } else if msg == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(panel_proc), id);
        }
        DefSubclassProc(h, msg, w, l)
    }
}

pub fn decorate_panel<T: ComponentHandle + 'static>(panel: slint::Weak<T>, width_dip: i32) {
    // Winit may create the HWND after show() returns. Apply the task switcher
    // icon on each new HWND, including when a closed panel is opened again.
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let Some(d) = panel.upgrade() else { return };
        if !d.window().is_visible() {
            return;
        }
        let Some(h) = hwnd(&d) else {
            slint::Timer::single_shot(std::time::Duration::from_millis(16), move || {
                decorate_panel(panel, width_dip)
            });
            return;
        };
        let icon = app_icon_handle();
        unsafe {
            SetWindowSubclass(h, Some(panel_proc), 2, width_dip as usize);
            if !icon.is_null() {
                SendMessageW(h, WM_SETICON, ICON_BIG as usize, icon as isize);
            }
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                h,
                DWMWA_WINDOW_CORNER_PREFERENCE as _,
                (&raw const corner).cast(),
                4,
            );
        }
    });
}
fn issue(code: i32) {
    if code != 0 {
        let _ = slint::invoke_from_event_loop(move || {
            let handle = METER.with_borrow(|v| v.as_ref().and_then(|v| v.upgrade()));
            if let Some(ui) = handle {
                ui.invoke_action(code)
            }
        });
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize, _: usize, _: usize) -> isize {
    unsafe {
        if RESTART.with(|v| *v == msg) {
            issue(20)
        }
        match msg {
            TRAY => {
                match l as u32 {
                    WM_RBUTTONUP => issue(21),
                    WM_LBUTTONUP => issue(9),
                    WM_LBUTTONDBLCLK => issue(10),
                    _ => {}
                }
                return 0;
            }
            WM_EXITSIZEMOVE | WM_DPICHANGED => issue(11),
            WM_SETTINGCHANGE | WM_THEMECHANGED => issue(12),
            WM_DISPLAYCHANGE => issue(13),
            WM_SYSCOMMAND if w & 0xfff0 == SC_MINIMIZE as usize => {
                issue(4);
                return 0;
            }
            _ => {}
        }
        DefSubclassProc(h, msg, w, l)
    }
}
fn tray_data(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: h,
        uID: 1,
        ..Default::default()
    }
}
fn put(buf: &mut [u16], s: &str) {
    for (a, c) in buf.iter_mut().zip(s.encode_utf16()) {
        *a = c
    }
}
pub fn install(ui: &Meter) -> bool {
    let Some(h) = hwnd(ui) else { return false };
    METER.with_borrow_mut(|v| *v = Some(ui.as_weak()));
    unsafe {
        if SetWindowSubclass(h, Some(proc), 1, 0) == 0 {
            return false;
        }
        let mut d = tray_data(h);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = TRAY;
        d.hIcon = app_icon_handle();
        if d.hIcon.is_null() {
            d.hIcon = LoadIconW(null_mut(), IDI_APPLICATION)
        }
        put(&mut d.szTip, "Codex Meter");
        Shell_NotifyIconW(NIM_ADD, &d) != 0
    }
}
pub fn remove(h: HWND) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &tray_data(h));
        RemoveWindowSubclass(h, Some(proc), 1);
    }
}
pub fn alert(h: HWND, s: &str) {
    unsafe {
        let mut d = tray_data(h);
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_INFO;
        put(&mut d.szInfoTitle, "Codex Meter");
        put(&mut d.szInfo, s);
        Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}
pub fn menu(h: HWND, c: &Config) {
    unsafe {
        let menu = CreatePopupMenu();
        let entries = [
            (9, "表示 / 非表示", "Show / hide", false),
            (3, "コンパクト", "Compact", c.small),
            (7, "使用量の詳細", "Usage details", false),
            (14, "設定…", "Settings…", false),
            (0, "", "", false),
            (6, "最前面に表示", "Always on top", c.pin),
            (15, "クリックスルー", "Click through", c.pass),
            (16, "位置を固定", "Lock position", c.lock),
            (17, "位置をリセット", "Reset position", false),
            (18, "タスクバーに表示", "Show on taskbar", c.task),
            (0, "", "", false),
            (19, "終了", "Quit", false),
        ];
        for (id, jp, en, checked) in entries {
            AppendMenuW(
                menu,
                if id == 0 {
                    MF_SEPARATOR
                } else if checked {
                    MF_CHECKED
                } else {
                    MF_STRING
                },
                id,
                wide(if c.jp { jp } else { en }).as_ptr(),
            );
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            h,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(h, WM_NULL, 0, 0);
        issue(cmd);
    }
}
pub fn drag(h: HWND) {
    unsafe {
        PostMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
    }
}
pub fn show(h: HWND, visible: bool) {
    unsafe {
        ShowWindow(h, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if visible {
            SetForegroundWindow(h);
        }
    }
}
pub fn visible(h: HWND) -> bool {
    unsafe { IsWindowVisible(h) != 0 }
}
pub fn style(h: HWND, c: &Config) {
    unsafe {
        let mut ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let old = ex;
        ex &= !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_LAYERED);
        ex |= if c.task {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW
        };
        if c.pass {
            ex |= WS_EX_TRANSPARENT
        }
        if c.pass || c.opacity < 100 {
            ex |= WS_EX_LAYERED
        }
        let redraw = (old ^ ex) & (WS_EX_TOOLWINDOW | WS_EX_APPWINDOW) != 0 && visible(h);
        if redraw {
            ShowWindow(h, SW_HIDE);
        }
        SetWindowLongW(h, GWL_EXSTYLE, ex as i32);
        if ex & WS_EX_LAYERED != 0 {
            SetLayeredWindowAttributes(
                h,
                0,
                (c.opacity.clamp(35, 100) as f32 * 2.55).round() as u8,
                LWA_ALPHA,
            );
        }
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            (&raw const corner).cast(),
            4,
        );
        let dark = (!c.light()) as i32;
        DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE as _,
            (&raw const dark).cast(),
            4,
        );
        SetWindowPos(
            h,
            if c.pin { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        );
        if redraw {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
}
pub fn place(h: HWND, c: &mut Config, restore: bool) {
    unsafe {
        let mut rect = RECT::default();
        GetWindowRect(h, &mut rect);
        let slot = &mut c.positions[c.small as usize];
        let [mut x, mut y] = if restore {
            *slot
        } else {
            [rect.left, rect.top]
        };
        let reset = x == i32::MIN;
        let monitor = if reset {
            MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST)
        };
        let mut m = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut m) == 0 {
            return;
        }
        let r = m.rcWork;
        // Slint can have a per-window scale override. Use the same coordinate system as the renderer.
        let scale = METER
            .with_borrow(|w| {
                w.as_ref()
                    .and_then(|w| w.upgrade())
                    .map(|ui| ui.window().scale_factor())
            })
            .unwrap_or_else(|| GetDpiForWindow(h) as f32 / 96.);
        let (w, ht) = if c.small { (700., 136.) } else { (460., 490.) };
        let width = (w * scale).round() as i32;
        let height = (ht * scale).round() as i32;
        if reset {
            x = r.right - width - 24;
            y = r.bottom - height - 24
        }
        fn snap(v: i32, lo: i32, hi: i32) -> i32 {
            if v < lo + 12 {
                lo
            } else if v > hi - 12 {
                hi.max(lo)
            } else {
                v
            }
        }
        x = snap(x, r.left, r.right - width);
        y = snap(y, r.top, r.bottom - height);
        SetWindowPos(
            h,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        *slot = [x, y];
    }
}
pub fn startup(on: bool) -> bool {
    unsafe {
        let mut k = null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            windows_sys::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
            0,
            KEY_SET_VALUE,
            &mut k,
        ) != 0
        {
            return false;
        }
        let key = windows_sys::w!("CodexMeter");
        let ok = if on {
            let path = wide(&format!(
                "\"{}\"",
                std::env::current_exe().unwrap_or_default().display()
            ));
            RegSetValueExW(
                k,
                key,
                0,
                REG_SZ,
                path.as_ptr().cast(),
                (path.len() * 2) as u32,
            ) == 0
        } else {
            matches!(RegDeleteValueW(k, key), 0 | ERROR_FILE_NOT_FOUND)
        };
        RegCloseKey(k);
        ok
    }
}
