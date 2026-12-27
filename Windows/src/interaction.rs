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
    wait_exit: bool,
    blocked_until: Option<Instant>,
    pub full: bool,
    pub transit: Option<Instant>,
    pub moving: bool,
    pub stack_clock: timing::StackClock,
    buttons: bool,
    inside: bool,
    pub hover: HWND,
    since: Instant,
    ctrl: bool,
    alt: bool,
    tap: Option<Instant>,
    used: bool,
}
impl Gestures {
    pub fn manual(&mut self, collapsing: bool) {
        self.auto = false;
        self.wait_exit = collapsing;
        self.since = Instant::now();
        self.blocked_until = Some(self.since + std::time::Duration::from_millis(320));
    }
    fn pointer(
        &mut self,
        expanded: bool,
        inside: bool,
        pressed: bool,
        buttons: bool,
        now: Instant,
    ) -> Option<bool> {
        let clicked = buttons && !self.buttons;
        if self.buttons && !buttons {
            self.since = now;
        }
        self.buttons = buttons;
        if self.inside != inside {
            self.inside = inside;
            self.since = now;
        }
        if clicked && !inside && self.auto && expanded && !pressed {
            self.manual(true);
            return Some(false);
        }
        self.hover_action(expanded, inside, pressed || buttons, now)
    }
    fn hover_action(
        &mut self,
        expanded: bool,
        inside: bool,
        pressed: bool,
        now: Instant,
    ) -> Option<bool> {
        if pressed || self.blocked_until.is_some_and(|until| now < until) {
            self.since = now;
            return None;
        }
        if self.wait_exit {
            if !inside {
                self.wait_exit = false;
            }
            self.since = now;
            return None;
        }
        let elapsed = now.saturating_duration_since(self.since).as_millis();
        if inside && !expanded && elapsed >= 450 {
            self.auto = true;
            self.since = now;
            return Some(true);
        }
        if !inside && expanded && self.auto && elapsed >= 1200 {
            self.manual(true);
            return Some(false);
        }
        None
    }

    pub fn new(opts: u8) -> Self {
        Self {
            opts,
            auto: false,
            wait_exit: false,
            blocked_until: None,
            full: false,
            transit: None,
            moving: false,
            stack_clock: Default::default(),
            buttons: false,
            inside: false,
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
        if !self.hidden && !g.full && g.opts & (HOVER | GAME) == HOVER {
            let inside = !hover.is_null() && self.cards.iter().any(|c| c.h == hover && !c.pin);
            let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
                .iter()
                .any(|&key| GetAsyncKeyState(key as _) < 0);
            let busy = pressed
                || g.transit.is_some()
                || self
                    .cards
                    .iter()
                    .any(|c| !c.pin && (c.arrival.is_some() || c.closing.is_some()));
            if let Some(show) = g.pointer(self.expanded, inside, busy, buttons, now) {
                self.expanded = show;
                self.offset = 0;
                self.page = 0;
                self.refresh();
            }
        } else {
            g.since = now;
            g.buttons = false;
            g.inside = false;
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn outside_press_only_collapses_automatic_expansion() {
        let mut g = Gestures::new(HOVER);
        let start = g.since;
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(g.pointer(false, true, false, true, at(0)), None);
        assert_eq!(g.pointer(false, true, false, true, at(500)), None);
        assert_eq!(g.pointer(false, true, false, false, at(510)), None);
        assert_eq!(g.pointer(false, true, false, false, at(960)), Some(true));
        assert_eq!(g.pointer(true, true, true, true, at(990)), None);
        assert_eq!(g.pointer(true, false, true, true, at(1000)), None);
        assert_eq!(g.pointer(true, false, false, false, at(1010)), None);
        assert_eq!(g.pointer(true, false, false, true, at(1020)), Some(false));
        g.manual(false);
        assert_eq!(g.pointer(true, false, false, false, at(2010)), None);
        assert_eq!(g.pointer(true, false, false, true, at(2020)), None);
    }
    #[test]
    fn repeated_motion_does_not_restart_hover_or_count_time_away_during_drag() {
        let mut g = Gestures::new(HOVER);
        let start = g.since;
        let at = |ms| start + Duration::from_millis(ms);
        for t in [0, 120, 220, 440] {
            assert_eq!(g.pointer(false, true, false, false, at(t)), None);
        }
        assert_eq!(g.pointer(false, true, false, false, at(450)), Some(true));
        assert_eq!(g.pointer(true, false, true, true, at(500)), None);
        assert_eq!(g.pointer(true, false, false, false, at(2100)), None);
        assert_eq!(g.pointer(true, false, false, false, at(3299)), None);
        assert_eq!(g.pointer(true, false, false, false, at(3300)), Some(false));
    }
    #[test]
    fn hover_and_latch() {
        let mut g = Gestures::new(HOVER);
        let start = g.since;
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(g.hover_action(false, true, false, at(449)), None);
        assert_eq!(g.hover_action(false, true, false, at(450)), Some(true));
        g.since = at(500);
        assert_eq!(g.hover_action(true, false, false, at(1699)), None);
        assert_eq!(g.hover_action(true, false, false, at(1700)), Some(false));
        assert_eq!(g.hover_action(false, true, false, at(2700)), None);
        g.manual(false);
        assert_eq!(g.hover_action(true, false, false, at(5000)), None);
        g.manual(true);
        assert_eq!(g.hover_action(false, true, false, at(6000)), None);
        assert_eq!(g.hover_action(false, false, false, at(6200)), None);
        assert_eq!(g.hover_action(false, true, false, at(6700)), Some(true));
    }
}
