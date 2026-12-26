use super::*;
pub const HOVER: u8 = 1;
pub const CTRL: u8 = 2;
pub const GAME: u8 = 4;
pub const COPY: u8 = 8;
pub const START: u8 = 16;
pub fn option(bits: u8, bit: u8, caption: &str) -> String {
    format!("{}{}", if bits & bit != 0 { "✓ " } else { "" }, caption)
}
pub fn startup(enable: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let mut c = std::process::Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/reg.exe"),
    );
    c.creation_flags(0x08000000).args([
        if enable { "add" } else { "delete" },
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        "/v",
        "BetterShot",
        "/f",
    ]);
    if enable {
        c.args(["/t", "REG_SZ", "/d", &format!("\"{}\"", path.display())]);
    }
    c.status().is_ok_and(|s| s.success())
}
pub fn send(path: &Path) {
    for base in ["ProgramFiles", "LOCALAPPDATA"] {
        if let Some(dir) = std::env::var_os(base) {
            let bin = PathBuf::from(dir)
                .join(if base == "ProgramFiles" {
                    "LocalSend"
                } else {
                    "Programs/LocalSend"
                })
                .join("localsend_app.exe");
            if bin.is_file() && std::process::Command::new(bin).arg(path).spawn().is_ok() {
                return;
            }
        }
    }
    unsafe { warn("请安装 LocalSend，然后在发送页选择接收设备。") }
}
unsafe fn fullscreen() -> bool {
    let h = GetForegroundWindow();
    if h.is_null() || h == GetDesktopWindow() || h == GetShellWindow() {
        return false;
    }
    let mut class = [0; 64];
    let n = GetClassNameW(h, class.as_mut_ptr(), 64);
    if matches!(
        String::from_utf16_lossy(&class[..n as usize]).as_str(),
        "WorkerW" | "Progman" | "BetterShot.Native" | "Shell_TrayWnd"
    ) {
        return false;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as _;
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    let r = mi.rcMonitor;
    let mut b: RECT = zeroed();
    GetWindowRect(h, &mut b) != 0
        && b.left <= r.left
        && b.top <= r.top
        && b.right >= r.right
        && b.bottom >= r.bottom
}
pub struct Gestures {
    pub opts: u8,
    pub auto: bool,
    pub full: bool,
    pub transit: Option<Instant>,
    pub moving: bool,
    pub hover: HWND,
    since: Instant,
    ctrl: bool,
    alt: bool,
    tap: Option<Instant>,
    used: bool,
}
impl Gestures {
    pub fn new(opts: u8) -> Self {
        Self {
            opts,
            auto: false,
            full: false,
            transit: None,
            moving: false,
            hover: null_mut(),
            since: Instant::now(),
            ctrl: false,
            alt: false,
            tap: None,
            used: false,
        }
    }
}
impl App {
    pub unsafe fn gestures(&mut self, pressed: bool) -> bool {
        let g = &mut self.g;
        g.full = fullscreen();
        let h = WindowFromPoint(cursor());
        let now = Instant::now();
        let hover = if self.cards.iter().any(|c| c.h == h) {
            h
        } else {
            null_mut()
        };
        if hover != g.hover {
            if !g.hover.is_null() {
                InvalidateRect(g.hover, std::ptr::null(), 0);
            }
            if !hover.is_null() {
                InvalidateRect(hover, std::ptr::null(), 0);
            }
            g.hover = hover;
            g.since = now;
        }
        let alt = GetAsyncKeyState(VK_MENU as _) < 0;
        for c in &mut self.cards {
            if c.h == hover && alt && !g.alt {
                c.share = !c.share;
                InvalidateRect(c.h, std::ptr::null(), 0);
            }
            if c.h != hover && c.share {
                c.share = false;
                InvalidateRect(c.h, std::ptr::null(), 0);
            }
        }
        g.alt = alt;
        if !pressed && !self.hidden && g.opts & HOVER != 0 {
            if !hover.is_null()
                && !self.expanded
                && g.since.elapsed().as_millis() >= 450
                && self.cards.iter().any(|c| c.h == hover && !c.pin)
            {
                self.expanded = true;
                g.auto = true;
                self.refresh();
            } else if hover.is_null() && g.auto && g.since.elapsed().as_millis() >= 1200 {
                self.expanded = false;
                g.auto = false;
                self.offset = 0;
                self.refresh();
            }
        }
        let g = &mut self.g;
        let ctrl = GetAsyncKeyState(VK_CONTROL as _) < 0;
        if ctrl && !g.ctrl {
            g.used = false;
        }
        if ctrl && (0x20..=0x5a).any(|k| GetAsyncKeyState(k) < 0) {
            g.used = true;
            g.tap = None;
        }
        let released = g.ctrl && !ctrl && !g.used;
        g.ctrl = ctrl;
        if released && g.opts & CTRL != 0 && !g.full && g.opts & GAME == 0 {
            if g.tap.take().is_some_and(|t| t.elapsed().as_millis() < 350) {
                return true;
            }
            g.tap = Some(now);
        }
        false
    }
    pub fn wobble(&self, h: HWND) -> f32 {
        if self.g.hover == h && !self.g.moving && self.g.since.elapsed().as_millis() < 800 {
            -0.025 * (self.g.since.elapsed().as_secs_f32() * std::f32::consts::TAU / 0.8).sin()
        } else {
            0.
        }
    }
    pub unsafe fn transit_target(&self) -> POINT {
        let mut id: NOTIFYICONIDENTIFIER = zeroed();
        id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as _;
        id.hWnd = self.owner;
        id.uID = 1;
        let mut r = zeroed();
        if Shell_NotifyIconGetRect(&id, &mut r) == 0 {
            POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            }
        } else {
            let b = area(self.anchor);
            POINT {
                x: b.right - 80,
                y: b.bottom,
            }
        }
    }
}
