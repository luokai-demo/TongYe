//! Lightweight bootstrap UI. Each fixed entry point contains this loader.
mod paint;
#[cfg(test)]
mod tests;
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::Instant,
};
use tongye_rust::{
    ipc::{quit_and_wait, wide},
    release::{ENTRIES, session_active},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const WIDTH: i32 = 516;
const HEIGHT: i32 = 360;
fn px(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}
fn bounds([x, y, w, h]: [i32; 4], dpi: i32) -> RECT {
    RECT {
        left: px(x, dpi),
        top: px(y, dpi),
        right: px(x + w, dpi),
        bottom: px(y + h, dpi),
    }
}
const WM_MOUSELEAVE: u32 = 0x02a3;
const CANCEL: u32 = WM_APP + 11;
type Job = Box<dyn FnOnce(&Path) -> Result<()> + Send>;

#[derive(PartialEq, Clone, Copy)]
enum Action {
    Change,
    Cancel,
    Accept,
}
use Action::*;
struct Button(Action, &'static str, [i32; 4]);
enum Screen {
    Ready,
    ConfirmExit,
    Busy(Instant),
    Complete,
    Error(String),
}
#[derive(Debug, PartialEq)]
pub enum Mode {
    Install,
    Update(String),
    Current(String),
    Remove,
}
impl Mode {
    pub fn for_target(path: &Path, version: &str, public: &[u8]) -> Self {
        match super::installed_version(path, public) {
            None => Self::Install,
            Some(old) if tongye_rust::release::newer(version, &old) => Self::Update(old),
            Some(old) => Self::Current(old),
        }
    }
    fn title(&self) -> &'static str {
        match self {
            Self::Install => "安装同页",
            Self::Remove => "卸载同页",
            Self::Update(_) => "更新同页",
            Self::Current(_) => "同页已安装",
        }
    }
}

struct Setup {
    target: PathBuf,
    version: String,
    mode: Mode,
    screen: Screen,
    hover: Option<Action>,
    down: Option<Action>,
    focus: Option<Action>,
}
impl Setup {
    fn default_action(&self) -> Action {
        if matches!(self.screen, Screen::ConfirmExit)
            || (self.mode == Mode::Remove && matches!(self.screen, Screen::Ready))
        {
            Cancel
        } else {
            Accept
        }
    }

    fn confirm_exit(&mut self) -> Result<bool> {
        if matches!(self.mode, Mode::Update(_) | Mode::Remove) && session_active(&self.target)? {
            self.screen = Screen::ConfirmExit;
            self.focus = Some(Cancel);
            return Ok(true);
        }
        Ok(false)
    }

    fn buttons(&self) -> Vec<Button> {
        let primary = [366, 275, 106, 36];
        let cancel = [262, 275, 94, 36];
        let done = Button(Accept, "完成", primary);
        match &self.screen {
            Screen::Ready => {
                let mut choices = vec![];
                if self.mode != Mode::Remove {
                    choices.push(Button(Change, "更改…", [384, 129, 74, 28]));
                }
                if matches!(self.mode, Mode::Current(_)) {
                    choices.push(done);
                } else {
                    choices.push(Button(Cancel, "取消", cancel));
                    choices.push(Button(Accept, self.mode.title(), primary));
                }
                choices
            }
            Screen::ConfirmExit => vec![
                Button(Cancel, "暂不退出", [234, 275, 104, 36]),
                Button(
                    Accept,
                    if self.mode == Mode::Remove {
                        "退出并卸载"
                    } else {
                        "退出并更新"
                    },
                    [348, 275, 124, 36],
                ),
            ],
            Screen::Busy(_) => Vec::new(),
            Screen::Complete if self.mode != Mode::Remove => vec![
                Button(Cancel, "稍后", cancel),
                Button(Accept, "打开同页", primary),
            ],
            _ => vec![done],
        }
    }
    fn hit(&self, pt: LPARAM, dpi: i32) -> Option<Action> {
        let x = pt as i16 as i32;
        let y = (pt >> 16) as i16 as i32;
        self.buttons()
            .into_iter()
            .find(|b| {
                let r = bounds(b.2, dpi);
                (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
            })
            .map(|b| b.0)
    }
}
pub fn run(
    target: PathBuf,
    version: String,
    mode: Mode,
    job: impl FnOnce(&Path) -> Result<()> + Send + 'static,
) -> Result<()> {
    display(
        Setup {
            target,
            version,
            focus: (mode == Mode::Remove).then_some(Cancel),
            mode,
            screen: Screen::Ready,
            hover: None,
            down: None,
        },
        Some(Box::new(job)),
    )
}
pub fn error(text: String) -> Result<()> {
    display(
        Setup {
            target: Default::default(),
            version: String::new(),
            mode: Mode::Install,
            screen: Screen::Error(text),
            hover: None,
            down: None,
            focus: None,
        },
        None,
    )
}

fn folder_target(path: PathBuf) -> PathBuf {
    if path
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("TongyeRust"))
        || path.join("current.json").is_file()
        || path.join("data/tongye-rust.json").is_file()
    {
        path
    } else {
        path.join("TongyeRust")
    }
}

fn choose_folder(owner: HWND, target: &Path) -> Result<Option<PathBuf>> {
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND as Owner},
            System::Com::*,
            UI::Shell::*,
        },
        core::{HRESULT, w},
    };
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(w!("选择同页安装目录或其上级文件夹"))?;
        if let Some(dir) = target.ancestors().find(|p| p.is_dir())
            && let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                windows::core::PCWSTR(wide(&dir.to_string_lossy()).as_ptr()),
                None,
            )
        {
            let _ = dialog.SetFolder(&folder);
        }
        dialog.SetOkButtonLabel(w!("选择位置"))?;
        if let Err(e) = dialog.Show(Some(Owner(owner))) {
            if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(None);
            }
            return Err(e.into());
        }
        let value = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = value.to_string();
        CoTaskMemFree(Some(value.0.cast()));
        Ok(Some(folder_target(PathBuf::from(path?))))
    }
}

unsafe extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                PostMessageW(h, CANCEL, 0, 0);
                0
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    h,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                PostMessageW(h, WM_APP, 0, 0);
                0
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
fn display(mut ui: Setup, job: Option<Job>) -> Result<()> {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let module = GetModuleHandleW(null());
        let class = wide("Tongye.Setup");
        let wc = WNDCLASSW {
            // A double-click on Update must not also accept the exit prompt.
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            hIcon: LoadIconW(module, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let title = wide(if matches!(ui.screen, Screen::Error(_)) {
            "同页"
        } else {
            ui.mode.title()
        });
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0,
            0,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        let result = if h.is_null() {
            Err(std::io::Error::last_os_error().into())
        } else {
            let ret = event_loop(h, &mut ui, job);
            DestroyWindow(h);
            ret
        };
        UnregisterClassW(class.as_ptr(), module);
        CoUninitialize();
        result
    }
}

fn event_loop(h: HWND, ui: &mut Setup, mut job: Option<Job>) -> Result<()> {
    let renderer = paint::Renderer::new()?;
    let mut worker: Option<thread::JoinHandle<Result<()>>> = None;
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor);
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        ensure!(
            GetMonitorInfoW(
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
                &mut monitor
            ) != 0,
            "无法确定显示器"
        );
        let r = monitor.rcWork;
        SetWindowPos(
            h,
            null_mut(),
            r.left,
            r.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let dpi = GetDpiForWindow(h) as i32;
        let width = px(WIDTH, dpi);
        let height = px(HEIGHT, dpi);
        SetWindowPos(
            h,
            null_mut(),
            (r.left + r.right - width) / 2,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            SWP_NOACTIVATE,
        );
        renderer.draw(h, ui)?;
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let mut choice = None;
            let dpi = GetDpiForWindow(h).max(96) as i32;
            if msg.hwnd != h {
                DispatchMessageW(&msg);
                continue;
            }
            match msg.message {
                WM_APP => {}
                CANCEL => choice = Some(Cancel),
                WM_MOUSEMOVE => {
                    let next = ui.hit(msg.lParam, dpi);
                    SetCursor(LoadCursorW(
                        null_mut(),
                        if next.is_some() { IDC_HAND } else { IDC_ARROW },
                    ));
                    if next == ui.hover {
                        continue;
                    }
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    });
                    ui.hover = next;
                    ui.focus = None;
                }
                WM_MOUSELEAVE => ui.hover = None,
                WM_LBUTTONDBLCLK => continue,
                WM_LBUTTONDOWN => {
                    ui.down = ui.hit(msg.lParam, dpi);
                    ui.hover = ui.down;
                    ui.focus = None;
                    if ui.down.is_some() {
                        SetCapture(h);
                    } else {
                        SendMessageW(h, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
                    }
                }
                WM_LBUTTONUP => {
                    ReleaseCapture();
                    let down = ui.down.take();
                    ui.hover = ui.hit(msg.lParam, dpi);
                    if down == ui.hover {
                        choice = down;
                    }
                }
                WM_KEYDOWN => {
                    let buttons = ui.buttons();
                    if buttons.is_empty() || msg.lParam & (1 << 30) != 0 {
                        continue;
                    }
                    match msg.wParam as u16 {
                        VK_ESCAPE => choice = Some(Cancel),
                        VK_RETURN | VK_SPACE => {
                            choice = Some(ui.focus.unwrap_or_else(|| ui.default_action()));
                        }
                        key @ (VK_TAB | VK_LEFT | VK_RIGHT) => {
                            let back =
                                key == VK_LEFT || key == VK_TAB && GetKeyState(VK_SHIFT as i32) < 0;
                            let n = buttons.len();
                            let i = buttons.iter().position(|b| Some(b.0) == ui.focus).map_or(
                                if back { n - 1 } else { 0 },
                                |i| {
                                    if back { (i + n - 1) % n } else { (i + 1) % n }
                                },
                            );
                            ui.hover = None;
                            ui.focus = Some(buttons[i].0);
                        }
                        _ => continue,
                    }
                }
                WM_TIMER if msg.wParam == 1 => {
                    if worker.as_ref().is_some_and(|w| w.is_finished()) {
                        KillTimer(h, 1);
                        let result = worker
                            .take()
                            .unwrap()
                            .join()
                            .map_err(|_| anyhow::anyhow!("操作意外中断"))?;
                        result?;
                        ui.screen = Screen::Complete;
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    continue;
                }
            }
            if let Some(action) = choice
                && worker.is_none()
            {
                ui.hover = None;
                ui.focus = None;
                match action {
                    Cancel => break,
                    Change => {
                        if let Some(folder) = choose_folder(h, &ui.target)? {
                            ui.mode = Mode::for_target(
                                &folder,
                                &ui.version,
                                &tongye_rust::release::trust()?,
                            );
                            ui.target = folder;
                            SetWindowTextW(h, wide(ui.mode.title()).as_ptr());
                        }
                    }
                    Accept if matches!(ui.screen, Screen::Ready) && ui.confirm_exit()? => {
                        SetWindowTextW(h, wide("同页正在运行").as_ptr());
                    }
                    Accept => match ui.screen {
                        Screen::Ready if matches!(ui.mode, Mode::Current(_)) => break,
                        Screen::Ready | Screen::ConfirmExit => {
                            let close = matches!(ui.screen, Screen::ConfirmExit);
                            let work = job.take().context("操作已完成")?;
                            let path = ui.target.clone();
                            ensure!(SetTimer(h, 1, 32, None) != 0, "无法启动安装进度");
                            ui.screen = Screen::Busy(Instant::now());
                            SetWindowTextW(h, wide(ui.mode.title()).as_ptr());
                            worker = Some(thread::spawn(move || {
                                // The user can exit manually while the confirmation is open.
                                if close && session_active(&path)? {
                                    quit_and_wait(&path.join("data"))?;
                                }
                                work(&path)
                            }));
                        }
                        Screen::Complete if ui.mode != Mode::Remove => {
                            std::process::Command::new(ui.target.join(ENTRIES[0])).spawn()?;
                            break;
                        }
                        _ => break,
                    },
                }
            }
            if let Err(error) = renderer.draw(h, ui) {
                if let Some(worker) = worker.take() {
                    let _ = worker.join();
                }
                return Err(error);
            }
        }
    }
    if let Some(worker) = worker {
        worker.join().map_err(|_| anyhow::anyhow!("操作中断"))??;
    }
    Ok(())
}
