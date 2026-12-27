#![windows_subsystem = "windows"]
use std::{
    fs,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{DataExchange::*, LibraryLoader::*, Memory::*, Ole::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};
mod interaction;
use interaction::*;
mod localsend;
mod native;
mod popup;
mod preview;
mod toolbar;
use popup::menu;
mod compositor;
mod timing;
use compositor::PAD;
mod compare;
mod editor;
mod frame;
use frame::*;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
unsafe fn cursor() -> POINT {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    p
}
unsafe fn area(p: POINT) -> RECT {
    let mut m: MONITORINFO = zeroed();
    m.cbSize = size_of::<MONITORINFO>() as _;
    GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m);
    m.rcWork
}
unsafe fn warn(s: &str) {
    MessageBoxW(
        null_mut(),
        wide(s).as_ptr(),
        w!("BetterShot"),
        MB_ICONWARNING | MB_TOPMOST,
    );
}
const TRAY: u32 = WM_APP + 1;
const PAINT: u32 = WM_APP + 2;
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    static TASKBAR: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    if m >= 0xc000 && m == *TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated"))) {
        PostMessageW(h, WM_APP + 3, 0, 0);
        return 0;
    }
    match m {
        WM_SETTINGCHANGE => {
            PostMessageW(h, WM_APP + 12, 0, 0);
            0
        }
        WM_NCHITTEST if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED != 0 => {
            let mut edges = zeroed();
            GetWindowRect(h, &mut edges);
            let scale = GetDpiForWindow(h).max(96) as f32 / 96.;
            let dx = b as i16 as i32 - edges.left - PAD;
            let dy = (b >> 16) as i16 as i32 - edges.top - PAD;
            let control = GetWindowLongPtrW(h, GWLP_USERDATA);
            if control == 1 && compositor::close_hit(dx, dy, scale) {
                return HTCLIENT as _;
            }
            let inset = PAD
                - if control == 2 {
                    (16. * scale).round() as i32
                } else {
                    (3. * scale).round() as i32
                };
            InflateRect(&mut edges, -inset, -inset);
            if PtInRect(
                &edges,
                POINT {
                    x: b as i16 as i32,
                    y: (b >> 16) as i16 as i32,
                },
            ) != 0
            {
                HTCLIENT as _
            } else {
                HTTRANSPARENT as _
            }
        }
        WM_MOUSEACTIVATE if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE != 0 => {
            MA_NOACTIVATE as _
        }
        WM_PAINT => {
            ValidateRect(h, std::ptr::null());
            PostMessageW(h, PAINT, 0, 0);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLIPBOARDUPDATE | TRAY | WM_CLOSE => {
            PostMessageW(h, m + 100, a, b);
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
unsafe fn window(extra: u32) -> HWND {
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | extra,
        w!("BetterShot.Native"),
        w!("BetterShot"),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        GetModuleHandleW(std::ptr::null()),
        null_mut(),
    )
}
unsafe fn pill(dc: HDC, r: RECT, c: u32) {
    let b = CreateSolidBrush(c);
    let prev = SelectObject(dc, b);
    let pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let d = r.bottom - r.top;
    RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d);
    SelectObject(dc, pen);
    SelectObject(dc, prev);
    DeleteObject(b);
}
unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    let brush = CreateSolidBrush(c);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
}
unsafe fn label(dc: HDC, r: RECT, s: &str, c: u32) {
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, c);
    DrawTextW(
        dc,
        wide(s).as_ptr(),
        -1,
        &mut { r },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}
unsafe fn select(test: bool, click_only: bool) -> Option<(Frame, RECT)> {
    let desk = rect(
        GetSystemMetrics(SM_XVIRTUALSCREEN),
        GetSystemMetrics(SM_YVIRTUALSCREEN),
        GetSystemMetrics(SM_CXVIRTUALSCREEN),
        GetSystemMetrics(SM_CYVIRTUALSCREEN),
    );
    let mut f = Frame::grab(null_mut(), desk)?;
    if test {
        // Asymmetric markers distinguish screen coordinates, vertical flips and RGB swaps.
        for y in 10..70 {
            for x in 10..110 {
                let i = ((y * f.w + x) * 4) as usize;
                f.data[i..i + 4].copy_from_slice(&[x as u8, y as u8, 177, 255]);
            }
        }
    }
    let h = window(0);
    if h.is_null() {
        return None;
    }
    // Use a single immutable screen snapshot for the bright selection and output.
    let mut dim = f.clone();
    for x in &mut dim.data {
        *x = (*x as u16 * 6 / 10) as u8;
    }
    SetWindowPos(
        h,
        HWND_TOPMOST,
        desk.left,
        desk.top,
        f.w,
        f.h,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(h);
    SetFocus(h);
    let mut start: Option<POINT> = None;
    let mut m: MSG = zeroed();
    SetTimer(h, 90, 30, None);
    if test {
        PostMessageW(h, WM_LBUTTONDOWN, 1, 10 | (10 << 16));
        if click_only {
            PostMessageW(h, WM_LBUTTONUP, 0, 10 | (10 << 16));
        } else {
            PostMessageW(h, WM_MOUSEMOVE, 1, 110 | (70 << 16));
            PostMessageW(h, WM_LBUTTONUP, 0, 110 | (70 << 16));
        }
    }
    // Cache the dimmed virtual desktop and reuse both DCs throughout selection.
    let dc = GetDC(h);
    let mem = CreateCompatibleDC(dc);
    let bmp = CreateCompatibleBitmap(dc, f.w, f.h);
    let old = SelectObject(mem, bmp);
    let bg = CreateCompatibleDC(dc);
    let dark = CreateCompatibleBitmap(dc, f.w, f.h);
    let prev = SelectObject(bg, dark);
    dim.draw(bg, rect(0, 0, f.w, f.h));
    drop(dim);
    let source = CreateCompatibleDC(dc);
    let (raw, bits) = compositor::dib(source, f.w, f.h);
    if !raw.is_null() {
        std::ptr::copy_nonoverlapping(f.data.as_ptr(), bits.cast::<u8>(), f.data.len());
    }
    let original = SelectObject(source, raw);
    let mut p = cursor();
    ScreenToClient(h, &mut p);
    let result = loop {
        if GetMessageW(&mut m, h, 0, 0) <= 0
            || m.message == WM_RBUTTONDOWN
            || m.message == WM_CLOSE + 100
            || GetAsyncKeyState(VK_ESCAPE as _) < 0
            || m.message == WM_KEYDOWN && m.wParam == 27
        {
            break None;
        }
        if matches!(m.message, WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP) {
            p = POINT {
                x: (m.lParam as i16 as i32).clamp(0, f.w),
                y: ((m.lParam >> 16) as i16 as i32).clamp(0, f.h),
            };
        }
        if m.message == WM_CAPTURECHANGED && start.is_some() && GetCapture() != h {
            break None;
        }
        if m.message == WM_LBUTTONDOWN {
            SetCapture(h);
            start = Some(p)
        }
        let a = start.unwrap_or(p);
        let r = rect(
            a.x.min(p.x),
            a.y.min(p.y),
            (a.x - p.x).abs(),
            (a.y - p.y).abs(),
        );
        if m.message == WM_LBUTTONUP && r.right - r.left > 1 && r.bottom - r.top > 1 {
            break Some((
                f.crop(r),
                rect(
                    desk.left + r.left,
                    desk.top + r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                ),
            ));
        }
        if m.message == WM_LBUTTONUP {
            break None;
        }
        if matches!(m.message, PAINT | WM_MOUSEMOVE | WM_LBUTTONDOWN) {
            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
            BitBlt(mem, 0, 0, f.w, f.h, bg, 0, 0, SRCCOPY);
            if start.is_some() {
                let rw = r.right - r.left;
                let rh = r.bottom - r.top;
                if rw > 0 && rh > 0 {
                    if raw.is_null() {
                        f.crop(r).draw(mem, r);
                    } else {
                        BitBlt(mem, r.left, r.top, rw, rh, source, r.left, r.top, SRCCOPY);
                    }
                }
                if test && rw == 100 && rh == 60 {
                    for (x, y) in [(11, 12), (50, 29), (106, 68)] {
                        assert_eq!(
                            GetPixel(mem, x, y),
                            177 | ((y as u32) << 8) | ((x as u32) << 16)
                        );
                    }
                }
                let info = rect(
                    (p.x - 65).clamp(0, (f.w - 130).max(0)),
                    if p.y < 40 { p.y + 15 } else { p.y - 36 },
                    130,
                    28,
                );
                pill(mem, info, 0x392b24);
                FrameRect(mem, &r, GetSysColorBrush(COLOR_HIGHLIGHT));
                label(
                    mem,
                    info,
                    &format!("{} × {}", r.right - r.left, r.bottom - r.top),
                    0xffffff,
                );
            } else {
                label(
                    mem,
                    rect(p.x - 135, p.y + 20, 270, 32),
                    "拖动框选 · 单击取消",
                    0xffffff,
                );
            }
            BitBlt(dc, 0, 0, f.w, f.h, mem, 0, 0, SRCCOPY);
        } else {
            DispatchMessageW(&m);
        }
    };
    SelectObject(mem, old);
    DeleteObject(bmp);
    DeleteDC(mem);
    SelectObject(source, original);
    DeleteObject(raw);
    DeleteDC(source);
    SelectObject(bg, prev);
    DeleteObject(dark);
    DeleteDC(bg);
    ReleaseDC(h, dc);
    ReleaseCapture();
    DestroyWindow(h);
    result
}
struct Card {
    h: HWND,
    f: Frame,
    original: Option<Frame>,
    layers: Vec<editor::Layer>,
    slide: bool,
    arrival: Option<(Instant, RECT)>,
    hold: Option<(POINT, Instant)>,
    path: PathBuf,
    saved: bool,
    backing: Option<PathBuf>,
    x: f32,
    y: f32,
    closing: Option<(Instant, bool)>,
    departure_size: (i32, i32),
    alpha: u8,
    pin: bool,
    zoom: bool,
    share: bool,
    placement: timing::Placement,
    transitioning: bool,
    motion: compositor::Motion,
    opacity: u8,
    compact: bool,
    front: bool,
    shift: (i32, i32),
    thumbnail: Option<(i32, i32, u32, Vec<u32>)>,
    expanded_pixels: Option<(i32, i32, u32, Vec<u32>)>,
    surface: Option<compositor::Surface>,
}
impl Card {
    unsafe fn new(f: Frame, path: PathBuf, p: POINT) -> Self {
        let h = window(WS_EX_NOACTIVATE | WS_EX_LAYERED);
        Self {
            h,
            f,
            path,
            original: None,
            layers: vec![],
            slide: false,
            arrival: None,
            hold: None,
            saved: false,
            backing: None,
            x: p.x as _,
            y: p.y as _,
            closing: None,
            departure_size: (0, 0),
            alpha: 255,
            pin: false,
            zoom: false,
            share: false,
            placement: Default::default(),
            transitioning: false,
            motion: Default::default(),
            opacity: 255,
            compact: false,
            front: false,
            shift: (0, 0),
            thumbnail: None,
            expanded_pixels: None,
            surface: None,
        }
    }
    unsafe fn local(&self, p: &mut POINT) {
        ScreenToClient(self.h, p);
        let mut r = zeroed();
        GetClientRect(self.h, &mut r);
        let (x, y) = self.motion.local(
            p.x as f32,
            p.y as f32,
            r.right - 2 * PAD,
            r.bottom - 2 * PAD,
        );
        p.x = x.round() as i32;
        p.y = y.round() as i32;
    }
    unsafe fn paint(&mut self, badge: usize, page: usize, target: Option<timing::Bounds>) {
        if self.transitioning {
            return;
        }
        let mut r = zeroed();
        GetClientRect(self.h, &mut r);
        r.right -= 2 * PAD;
        r.bottom -= 2 * PAD;
        if let Some([_, _, w, h]) = target {
            r = rect(0, 0, w, h);
        }
        let (w, h) = (r.right, r.bottom);
        if w < 1 || h < 1 {
            return;
        }
        let decor = compositor::Decor {
            origin: target.map(|[x, y, _, _]| POINT {
                x: x - PAD,
                y: y - PAD,
            }),
            compact: self.compact,
            layers: badge.min(3) as i32,
            close: !self.compact
                && self.closing.is_none()
                && self.arrival.is_none()
                && WindowFromPoint(cursor()) == self.h,
            badge: (self.compact && badge > 0 && self.closing.is_none() && self.arrival.is_none())
                .then(|| {
                    if page == 0 {
                        badge.to_string()
                    } else {
                        format!("{}/{}", page + 1, badge)
                    }
                }),
        };
        let dpi = GetDpiForWindow(self.h).max(96);
        let cacheable = !self.zoom
            && !self.pin
            && self.hold.is_none()
            && !self.share
            && self.arrival.is_none()
            && self.closing.is_none()
            && w * h <= 512 * 512;
        let cache = if self.compact {
            &mut self.thumbnail
        } else {
            &mut self.expanded_pixels
        };
        if cacheable {
            if let Some((cw, ch, cdpi, pixels)) = cache.as_ref() {
                if (*cw, *ch, *cdpi) == (w, h, dpi) {
                    compositor::present(self.h, pixels, w, h, &self.motion, self.opacity, decor);
                    return;
                }
            }
        }
        let mem = CreateCompatibleDC(null_mut());
        let (bmp, bits) = compositor::dib(mem, w, h);
        if bmp.is_null() {
            DeleteDC(mem);
            return;
        }
        let old = SelectObject(mem, bmp);
        fill(mem, r, 0xfdfdfd);
        let scale = GetDpiForWindow(self.h).max(96) as f32 / 96.;
        let inset = if self.compact {
            (1.2 * scale).round() as i32
        } else {
            0
        };
        let k = ((w - 2 * inset).max(1) as f32 / self.f.w as f32)
            .min((h - 2 * inset).max(1) as f32 / self.f.h as f32);
        let a = (self.f.w as f32 * k).round().max(1.) as i32;
        let b = (self.f.h as f32 * k).round().max(1.) as i32;
        let dst = rect((w - a) / 2, (h - b) / 2, a, b);
        if self.surface.is_none() {
            self.surface = compositor::Surface::new(&self.f).ok();
        }
        if self
            .surface
            .as_ref()
            .is_none_or(|s| s.draw(mem, r, dst).is_err())
        {
            self.surface = None;
            self.f.draw(mem, dst);
        }
        if let Some((p, t)) = self.hold.filter(|_| w >= 20 && h >= 20) {
            let duration = t.elapsed().as_secs_f32() / 0.5;
            let pen = CreatePen(PS_SOLID, 3, 0xff7a00);
            let previous = SelectObject(mem, pen);
            let cx = (p.x + 16).clamp(10, (w - 10).max(10));
            let cy = (p.y + 16).clamp(10, (h - 10).max(10));
            MoveToEx(mem, cx, cy - 9, null_mut());
            AngleArc(mem, cx, cy, 9, 90., -360. * duration.min(1.));
            SelectObject(mem, previous);
            DeleteObject(pen);
        }
        if self.share {
            fill(mem, rect(0, h - 34, w, 34), 0xffeded);
            label(mem, rect(0, h - 34, w, 34), "LocalSend →", 0x993322);
        }
        GdiFlush();
        let pixels = std::slice::from_raw_parts(bits, (w * h) as usize);
        if cacheable {
            *cache = Some((w, h, dpi, pixels.to_vec()));
        }
        let ok = compositor::present(self.h, pixels, w, h, &self.motion, self.opacity, decor);
        debug_assert!(ok);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
    }
    fn save(&mut self, dest: &Path) -> std::io::Result<()> {
        if let Some(original) = self.backing.take() {
            if original.is_file()
                && fs::read(&original)
                    .ok()
                    .zip(fs::read(&self.path).ok())
                    .is_some_and(|(a, b)| a == b)
            {
                fs::remove_file(&self.path)?;
                self.path = original;
                self.saved = true;
                return Ok(());
            }
        }
        if self.saved && self.path.is_file() {
            return Ok(());
        }
        fs::create_dir_all(dest)?;
        let path = dest.join(self.path.file_name().unwrap());
        let mut src = fs::File::open(&self.path)?;
        let mut out = fs::File::create_new(&path)?;
        if let Err(e) = std::io::copy(&mut src, &mut out).and_then(|_| out.sync_all()) {
            drop(out);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        drop(src);
        let _ = fs::remove_file(&self.path);
        self.path = path;
        self.saved = true;
        Ok(())
    }
    unsafe fn close(&mut self, dest: &Path, delete: bool) {
        if self.closing.is_some() {
            return;
        }
        if delete {
            if recycle(&self.path).is_err() {
                warn("无法移到回收站");
                return;
            }
        } else if let Err(e) = self.save(dest) {
            warn(&format!("保存失败，已保留卡片。{e}"));
            return;
        }
        let mut r = zeroed();
        GetClientRect(self.h, &mut r);
        self.departure_size = (r.right - 2 * PAD, r.bottom - 2 * PAD);
        self.closing = Some((Instant::now(), delete));
    }
}
fn millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn pictures() -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    unsafe {
        let mut path = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut path) == 0 {
            let mut len = 0;
            while *path.add(len) != 0 {
                len += 1
            }
            let p = std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len));
            windows_sys::Win32::System::Com::CoTaskMemFree(path.cast());
            return PathBuf::from(p);
        }
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Pictures")
}
fn open_folder(dir: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    fs::create_dir_all(dir)?;
    let path: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .map(|u| if u == 47 { 92 } else { u })
        .chain([0])
        .collect();
    let res = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if res as usize <= 32 {
        return Err(std::io::Error::other(format!(
            "Windows Shell 错误 {}",
            res as usize
        )));
    }
    Ok(())
}
unsafe fn file_action(path: &Path, reveal: bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    if !path.is_file() {
        return false;
    }
    let raw: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    if !reveal {
        return ShellExecuteW(
            null_mut(),
            w!("open"),
            raw.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32;
    }
    let id = ILCreateFromPathW(raw.as_ptr());
    if id.is_null() {
        return false;
    }
    let ok = SHOpenFolderAndSelectItems(id, 0, std::ptr::null(), 0) >= 0;
    ILFree(id);
    ok
}
fn folder(root: &Path) -> PathBuf {
    fs::read_to_string(root.join("folder.txt"))
        .ok()
        .map(|s| PathBuf::from(s.trim().trim_start_matches('\u{feff}')))
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| pictures().join("BetterShot"))
}
unsafe fn recycle(path: &Path) -> windows::core::Result<()> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
    let item: IShellItem =
        SHCreateItemFromParsingName(&windows::core::HSTRING::from(path.as_os_str()), None)?;
    op.SetOperationFlags(FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_SILENT | FOF_NOCONFIRMATION)?;
    op.DeleteItem(&item, None)?;
    op.PerformOperations()?;
    if op.GetAnyOperationsAborted()?.as_bool() || path.exists() {
        return Err(windows::core::Error::empty());
    }
    Ok(())
}
unsafe fn pick() -> Option<PathBuf> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
    d.Show(None).ok()?;
    let s = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let p = s.to_string().ok();
    CoTaskMemFree(Some(s.0.cast()));
    p.map(PathBuf::from)
}
unsafe fn animations_enabled() -> bool {
    let mut enabled = 1i32;
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut enabled as *mut i32).cast(),
        0,
    );
    enabled != 0
}
struct App {
    animate: bool,
    owner: HWND,
    root: PathBuf,
    dest: PathBuf,
    cards: Vec<Card>,
    closed: Vec<Vec<PathBuf>>,
    expanded: bool,
    corner: usize,
    anchor: POINT,
    hidden: bool,
    g: Gestures,
    offset: usize,
    page: usize,
}
fn stage_capture(f: &Frame, root: &Path, dest: &Path, first: u128) -> std::io::Result<PathBuf> {
    for id in first..first.saturating_add(1024) {
        let name = format!("BetterShot-{id}.png");
        if dest.join(&name).is_file() {
            continue;
        }
        let path = root.join(name);
        match f.save(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "无法分配新的截图文件名",
    ))
}
impl App {
    unsafe fn add(&mut self, f: Frame, p: POINT) {
        let path = match stage_capture(&f, &self.root, &self.dest, millis()) {
            Ok(path) => path,
            Err(e) => {
                warn(&e.to_string());
                return;
            }
        };
        if self.g.opts & COPY != 0 {
            f.copy(self.owner)
        }
        self.anchor = p;
        self.offset = 0;
        self.page = 0;
        self.cards.insert(0, Card::new(f, path, p));
        if !self.hidden {
            self.g.transit = None;
        }
        self.refresh();
    }
    unsafe fn refresh(&self) {
        for c in &self.cards {
            InvalidateRect(c.h, std::ptr::null(), 0);
        }
    }
    unsafe fn restore(&mut self) {
        if self.cards.iter().any(|c| c.closing.is_some()) {
            return;
        }
        let Some(batch) = self.closed.pop() else {
            return;
        };
        self.hidden = false;
        self.g.transit = None;
        self.page = 0;
        self.offset = 0;
        self.g.manual(false);
        let mut failed = vec![];
        for source in batch {
            let Some(f) = Frame::load_cache(&source) else {
                if source.exists() {
                    failed.push(source)
                }
                continue;
            };
            let path = self.root.join(source.file_name().unwrap());
            let copied = (|| -> std::io::Result<()> {
                let mut src = fs::File::open(&source)?;
                let mut out = fs::File::create_new(&path)?;
                if let Err(e) = std::io::copy(&mut src, &mut out).and_then(|_| out.sync_all()) {
                    drop(out);
                    let _ = fs::remove_file(&path);
                    return Err(e);
                }
                Ok(())
            })();
            if copied.is_err() {
                failed.push(source);
                continue;
            }
            let mut c = Card::new(f, path, self.anchor);
            c.backing = Some(source);
            self.cards.insert(0, c);
        }
        if !failed.is_empty() {
            self.closed.push(failed);
            warn("部分截图无法恢复，已保留记录供重试。");
        }
        self.refresh();
    }
    unsafe fn drag_latest(&mut self, h: HWND) {
        if let Some(latest) = self
            .cards
            .iter()
            .position(|c| !c.pin && c.closing.is_none())
        {
            self.page = 0;
            self.g.manual(true);
            self.tick();
            self.refresh();
            if drag(h, &self.cards[latest].path, &self.cards[latest].f).is_err() {
                warn("无法开始文件拖放");
            }
        }
    }
    unsafe fn flip(&mut self, up: bool) {
        let stack: Vec<_> = self.cards.iter().filter(|c| !c.pin).map(|c| c.h).collect();
        let n = stack.len();
        if n < 2 || self.cards.iter().any(|c| c.closing.is_some()) {
            return;
        }
        self.page = if up {
            (self.page + n - 1) % n
        } else {
            (self.page + 1) % n
        };
        self.g.manual(true);
        for j in (0..n.min(3)).rev() {
            SetWindowPos(
                stack[(self.page + j) % n],
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        self.refresh();
    }
    unsafe fn toggle_pin(&mut self, i: usize) {
        let n = self.cards.iter().filter(|c| c.pin).count();
        let c = &mut self.cards[i];
        c.pin = !c.pin;
        c.zoom = false;
        c.arrival = None;
        if c.pin {
            let r = area(cursor());
            let (w, h) = pin_size(&c.f, r);
            let cascade = (n % 5) as i32 * 24;
            c.x = ((r.left + r.right - w) / 2 + cascade).min(r.right - w) as f32;
            c.y = ((r.top + r.bottom - h) / 2 + cascade).min(r.bottom - h) as f32;
            SetWindowPos(
                c.h,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            c.alpha = 255;
            c.opacity = 255;
        }
        self.offset = 0;
        self.page = 0;
        self.refresh();
    }
    unsafe fn capture(&mut self) {
        // Freeze what was actually visible, including pins and floating cards.
        DwmFlush();
        if let Some((f, r)) = select(false, false) {
            let n = self.cards.len();
            self.add(
                f,
                POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                },
            );
            if self.cards.len() > n && !self.hidden {
                self.cards[0].arrival = Some((Instant::now(), r));
            }
        }
    }
    unsafe fn tick(&mut self) {
        self.tick_at(Instant::now());
    }
    unsafe fn tick_at(&mut self, now: Instant) {
        let r = area(self.anchor);
        let count = self.cards.iter().filter(|c| !c.pin).count();
        let animate = self.animate;
        if !animate {
            self.g.transit = None;
        }
        let transit = self.g.transit.and_then(|t| {
            let u = t.elapsed().as_secs_f32() / if self.hidden { 1.7 } else { 0.46 };
            if u >= 1. {
                self.g.transit = None;
                None
            } else {
                let v = u * u * (3. - 2. * u);
                Some((self.transit_target(), if self.hidden { v } else { 1. - v }))
            }
        });

        // offset is the number of newest shots skipped while scrolling back.
        self.offset = self.offset.min(count.saturating_sub(1));
        let end = count - self.offset;
        let mut first = 0;
        if self.expanded && count > 1 {
            let sizes: Vec<_> = self
                .cards
                .iter()
                .filter(|c| !c.pin)
                .rev()
                .take(end)
                .map(|c| {
                    let scale = GetDpiForWindow(c.h).max(96) as f32 / 96.;
                    card_size(&c.f, scale)
                })
                .collect();
            first = visible_start(&sizes, r.right - r.left, r.bottom - r.top);
        }
        let mut n = 0;
        let (mut col, mut used, mut widest) = (0, 0, 0);
        let mut done = vec![];
        let mut top: HWND = null_mut();
        let stack_angle = if !self.expanded && animate && count > 0 {
            self.g.stack_clock.sample(now, self.g.moving)
        } else {
            self.g.stack_clock = Default::default();
            0.
        };
        let len = self.cards.len();
        for k in 0..len {
            let i = if self.expanded { len - 1 - k } else { k };
            let c = &mut self.cards[i];
            let mut bounds: RECT = zeroed();
            GetWindowRect(c.h, &mut bounds);
            InflateRect(&mut bounds, -PAD, -PAD);
            let scale = GetDpiForWindow(c.h).max(96) as f32 / 96.;
            let j = if !self.expanded && !c.pin {
                (n + count - self.page % count) % count
            } else {
                n
            };
            if !c.pin {
                n += 1;
            }
            let compact = !self.expanded && !c.pin;
            let folding = c.compact != compact;
            c.compact = compact;
            let front = compact && j == 0;
            if front && !c.front {
                top = c.h;
            }
            if front != c.front {
                InvalidateRect(c.h, std::ptr::null(), 0);
            }
            c.front = front;
            let mut visible = c.pin
                || if compact {
                    j < 3
                } else {
                    (first..end).contains(&j)
                };
            let (mut w, mut h, mut margin, gap) = card_size(&c.f, scale);
            if compact {
                margin = (18. * scale).round() as i32;
            }
            if c.zoom {
                let k = ((r.right - r.left) as f32 * 0.65 / c.f.w as f32)
                    .min((r.bottom - r.top) as f32 * 0.7 / c.f.h as f32);
                w = (c.f.w as f32 * k).round().max(1.) as i32;
                h = (c.f.h as f32 * k).round().max(1.) as i32;
            }
            let (mut dx, mut dy) = (0, 0);
            if compact {
                w = (86. * scale).round() as i32;
                h = (66. * scale).round() as i32;
                (dx, dy) = stack_insets(self.corner, count, j, scale);
            } else if visible && !c.pin && !c.zoom {
                if used > 0 && used + h > r.bottom - r.top - 2 * margin {
                    col += widest + gap;
                    used = 0;
                    widest = 0;
                }
                dx = col;
                dy = used;
                used += h + gap;
                widest = widest.max(w);
                visible = col + w <= r.right - r.left - 2 * margin;
            }
            let mut x = if self.corner & 1 == 0 {
                r.right - margin - w - dx
            } else {
                r.left + margin + dx
            };
            let mut y = if self.corner & 2 == 0 {
                r.bottom - margin - h - dy
            } else {
                r.top + margin + dy
            };
            if c.zoom {
                x = (r.left + r.right - w) / 2;
                y = (r.top + r.bottom - h) / 2;
            }
            if c.pin {
                let monitor = area(POINT {
                    x: c.x as i32,
                    y: c.y as i32,
                });
                if !c.zoom {
                    (w, h) = pin_size(&c.f, monitor);
                }
                x = c.x as _;
                y = c.y as _;
            }
            let mut current = [
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
            ];
            let shown = IsWindowVisible(c.h) != 0;
            let unfold = animate && folding && !compact && !c.pin && visible && !shown;
            if unfold {
                let (sx, sy) = stack_insets(self.corner, count, 2, scale);
                let margin = (18. * scale).round() as i32;
                let sw = (86. * scale).round() as i32;
                let sh = (66. * scale).round() as i32;
                current = [
                    if self.corner & 1 == 0 {
                        r.right - margin - sw - sx
                    } else {
                        r.left + margin + sx
                    },
                    if self.corner & 2 == 0 {
                        r.bottom - margin - sh - sy
                    } else {
                        r.top + margin + sy
                    },
                    sw,
                    sh,
                ];
            }
            if !animate {
                c.arrival = None;
            }
            if animate
                && c.closing.is_none()
                && c.arrival.is_none()
                && transit.is_none()
                && (shown || unfold)
                && !c.zoom
                && !c.pin
                && c.shift == (0, 0)
                && current[2] > 4
                && current[3] > 4
            {
                [x, y, w, h] = c.placement.frame(now, current, [x, y, w, h], folding);
            } else {
                c.placement = Default::default();
            }
            if compact && shown && c.placement.active() {
                visible = true;
            }
            let mut alpha = c.alpha;
            if let Some((t, _)) = c.closing {
                let u = now.duration_since(t).as_secs_f32() / if c.slide { 0.22 } else { 0.45 };
                if c.departure_size.0 > 0 && c.departure_size.1 > 0 {
                    (w, h) = c.departure_size;
                }
                if !animate || u >= 1. {
                    done.push(i);
                    continue;
                }
                if c.slide {
                    let u = timing::ease_out(u);
                    let dir = if self.corner & 1 == 0 { 1. } else { -1. };
                    x = (c.x + dir * (w as f32 + 36. * scale) * 0.75 * u) as i32;
                    y = c.y as i32;
                    alpha = (alpha as f32 * (1. - u)) as u8;
                } else {
                    let (s, fade) = timing::shrink(u);
                    let (a, b) = ((w as f32 * s) as i32, (h as f32 * s) as i32);
                    x = c.x as i32 + (w - a) / 2;
                    y = c.y as i32 + (h - b) / 2;
                    w = a;
                    h = b;
                    alpha = (alpha as f32 * fade) as _;
                }
            } else if let Some((start, from)) = c.arrival {
                let u = (now.duration_since(start).as_secs_f32() / 0.30).min(1.);
                let progress = timing::lift(u);
                let mix = |src: i32, dst: i32| {
                    (dst as f32 + (src - dst) as f32 * (1. - progress)).round() as i32
                };
                x = mix(from.left, x);
                y = mix(from.top, y);
                w = mix(from.right - from.left, w);
                h = mix(from.bottom - from.top, h);
                c.x = x as f32;
                c.y = y as f32;
                if u >= 1. {
                    c.arrival = None;
                }
            } else {
                c.x = x as f32;
                c.y = y as f32;
            }
            x += c.shift.0;
            y += c.shift.1;
            if let Some((p, u)) = transit {
                if !c.pin {
                    x += ((p.x - x) as f32 * u) as i32;
                    y += ((p.y - y) as f32 * u) as i32;
                    w = (w as f32 * (1. - u)) as i32;
                    h = (h as f32 * (1. - u)) as i32;
                    alpha = (alpha as f32 * (1. - u)) as u8;
                }
            }
            let hover = c.h == self.g.hover
                && !compact
                && !self.g.moving
                && c.hold.is_none()
                && !c.zoom
                && !c.pin
                && c.closing.is_none()
                && c.arrival.is_none();
            let redraw =
                if compact && animate && visible && c.closing.is_none() && c.arrival.is_none() {
                    c.motion.stack(stack_angle, now)
                } else if animate {
                    c.motion.advance(hover, now)
                } else {
                    let changed = c.motion.lift != 0. || c.motion.angle != 0.;
                    c.motion = Default::default();
                    changed
                } || c.opacity != alpha;
            c.opacity = alpha;

            if self.g.full
                || self.g.opts & GAME != 0
                || (self.hidden && transit.is_none() && !c.pin)
                || !visible
            {
                c.transitioning = false;
                if IsWindowVisible(c.h) != 0 {
                    ShowWindow(c.h, SW_HIDE);
                }
                continue;
            }
            let was_transitioning = c.transitioning;
            let changing = c.placement.active()
                || c.arrival.is_some()
                || c.closing.is_some()
                || transit.is_some() && !c.pin;
            c.transitioning = changing;
            if changing {
                if !shown && !c.pin && (j == 0 || self.expanded) {
                    top = c.h;
                }
                if compositor::transition(c.h, &c.f, [x, y, w.max(1), h.max(1)], alpha, scale) {
                    if !shown {
                        ShowWindow(c.h, SW_SHOWNOACTIVATE);
                    }
                    continue;
                }
                c.transitioning = false;
            }
            if was_transitioning || redraw {
                InvalidateRect(c.h, std::ptr::null(), 0);
            }
            if was_transitioning
                || bounds.left != x
                || bounds.top != y
                || bounds.right - x != w
                || bounds.bottom - y != h
                || IsWindowVisible(c.h) == 0
                || c.closing.is_some()
            {
                if !c.pin && (j == 0 || self.expanded) && !shown {
                    top = c.h;
                }
                if !shown
                    || was_transitioning
                    || bounds.right - bounds.left != w
                    || bounds.bottom - bounds.top != h
                {
                    c.paint(
                        if j == 0 && !self.expanded { count } else { 0 },
                        self.page,
                        Some([x, y, w.max(1), h.max(1)]),
                    );
                    if !shown {
                        ShowWindow(c.h, SW_SHOWNOACTIVATE);
                    }
                    ValidateRect(c.h, std::ptr::null());
                } else {
                    SetWindowPos(
                        c.h,
                        HWND_TOPMOST,
                        x - PAD,
                        y - PAD,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                    );
                }
            }
        }
        if !self.expanded && !top.is_null() {
            if let Some(c) = self
                .cards
                .iter()
                .find(|c| c.front && IsWindowVisible(c.h) != 0)
            {
                top = c.h;
            }
        }
        if !top.is_null() {
            SetWindowPos(
                top,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        let mut batch = Vec::new();
        done.sort_unstable();
        for i in done.into_iter().rev() {
            let mut c = self.cards.remove(i);
            DestroyWindow(c.h);
            if !c.closing.take().unwrap().1 {
                batch.push(c.path);
            }
            self.refresh();
        }
        if !batch.is_empty() {
            self.closed.push(batch);
        }
    }
    unsafe fn batch(&mut self, idx: Option<usize>, delete: bool) {
        if self.cards.iter().any(|c| c.closing.is_some()) {
            return;
        }
        for (i, c) in self.cards.iter_mut().enumerate() {
            if idx.is_none_or(|j| j == i) {
                c.arrival = None;
                c.hold = None;
                c.close(&self.dest, delete)
            }
        }
        // Start after all potentially slow file operations; never split the batch across frames.
        let start = Instant::now();
        for c in &mut self.cards {
            if let Some((time, _)) = &mut c.closing {
                *time = start;
            }
        }
        self.offset = 0;
        self.page = 0;
    }
}
fn pin_size(f: &Frame, r: RECT) -> (i32, i32) {
    let k = 1f32
        .min((r.right - r.left) as f32 * 0.65 / f.w as f32)
        .min((r.bottom - r.top) as f32 * 0.7 / f.h as f32);
    (
        ((f.w as f32 * k).round() as i32 + 8).max(64),
        ((f.h as f32 * k).round() as i32 + 8).max(40),
    )
}
fn card_size(f: &Frame, scale: f32) -> (i32, i32, i32, i32) {
    let k = (220. * scale / f.w.max(f.h) as f32).min(1.);
    (
        (f.w as f32 * k).max(60. * scale).round() as i32,
        (f.h as f32 * k).max(48. * scale).round() as i32,
        (36. * scale).round() as i32,
        (46. * scale).round() as i32,
    )
}
fn visible_start(sizes: &[(i32, i32, i32, i32)], width: i32, height: i32) -> usize {
    for first in 0..sizes.len() {
        let (mut used, mut widest, mut col) = (0, 0, 0);
        if sizes[first..].iter().all(|&(w, h, margin, gap)| {
            if used > 0 && used + h > height - 2 * margin {
                col += widest + gap;
                widest = 0;
                used = 0;
            }
            widest = widest.max(w);
            used += h + gap;
            col + w <= width - 2 * margin
        }) {
            return first;
        }
    }
    sizes.len().saturating_sub(1)
}
// The macOS 106 x 90 stack is anchored as a unit. Coordinates here are
// distances to the active work-area edges, excluding the 18pt screen margin.
fn stack_insets(corner: usize, count: usize, depth: usize, scale: f32) -> (i32, i32) {
    let layers = count.clamp(1, 3);
    let px = |n: usize| (n as f32 * scale).round() as i32;
    let offset = px(5 * layers) - px(5 * depth.min(layers - 1));
    let x = if corner & 1 != 0 {
        offset
    } else {
        px(106) - px(86) - offset
    };
    let y = if corner & 2 != 0 {
        px(90) - px(66) - offset
    } else {
        offset
    };
    (x, y)
}
fn outward(along: i32, across: i32, ms: u128, scale: f32) -> bool {
    ms < 350 && along as f32 >= 45. * scale && along as f32 > across.abs() as f32 * 1.3
}
fn snap(old: usize, dx: i32, dy: i32, ms: u128, scale: f32, nearest: usize) -> usize {
    if ms >= 700 || (dx as f32).hypot(dy as f32) < 20. * scale {
        return nearest;
    }
    let limit = dx.abs().max(dy.abs()) as f32 * 0.55;
    let x = if dx.abs() as f32 >= limit {
        usize::from(dx < 0)
    } else {
        old & 1
    };
    let y = if dy.abs() as f32 >= limit {
        2 * usize::from(dy < 0)
    } else {
        old & 2
    };
    x | y
}
unsafe fn hot(h: HWND, key: u8) -> bool {
    RegisterHotKey(h, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, key as _) != 0
}
fn main() {
    unsafe { run() }
}
unsafe fn run() {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    OleInitialize(null_mut());
    let test = std::env::args().any(|x| x == "--self-test");
    let root = if test {
        std::env::temp_dir().join(format!("BetterShot-test-{}", millis()))
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("BetterShot")
    };
    if (if test {
        fs::create_dir(&root)
    } else {
        fs::create_dir_all(&root)
    })
    .is_err()
    {
        warn("无法创建 BetterShot 缓存");
        return;
    }
    if !test {
        let mutex = CreateMutexW(std::ptr::null(), 0, w!("Local\\BetterShot.Instance"));
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    let mut wc: WNDCLASSW = zeroed();
    wc.hInstance = GetModuleHandleW(std::ptr::null());
    wc.lpszClassName = w!("BetterShot.Native");
    wc.lpfnWndProc = Some(proc);
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.style = CS_DBLCLKS;
    RegisterClassW(&wc);
    let owner = window(0);
    assert!(!owner.is_null());
    let prefs = root.join("options");
    let opts = fs::read(&prefs)
        .unwrap_or_default()
        .first()
        .copied()
        .unwrap_or(0);
    let corner = fs::read(root.join("corner"))
        .ok()
        .and_then(|v| v.first().copied())
        .unwrap_or_default() as usize
        & 3;
    let mut app = App {
        animate: test || animations_enabled(),
        owner,
        dest: folder(&root),
        root,
        cards: vec![],
        closed: vec![],
        expanded: true,
        corner,
        anchor: cursor(),
        hidden: false,
        g: Gestures::new(opts),
        offset: 0,
        page: 0,
    };

    let mut tray: NOTIFYICONDATAW = zeroed();
    tray.cbSize = size_of::<NOTIFYICONDATAW>() as _;
    tray.hWnd = owner;
    tray.uID = 1;
    tray.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    tray.uCallbackMessage = TRAY;
    tray.hIcon = native::tray_icon(wc.hInstance, owner);
    tray.szTip[..11].copy_from_slice(&wide("BetterShot"));
    if Shell_NotifyIconW(NIM_ADD, &tray) == 0 {
        assert!(!test);
        warn("托盘初始化失败");
        return;
    }
    if test {
        assert!(!tray.hIcon.is_null());
        assert!(hot(owner, b'Q'));
        UnregisterHotKey(owner, 1);
        assert_ne!(AddClipboardFormatListener(owner), 0);
        RemoveClipboardFormatListener(owner);
        smoke(&mut app);
        // Continue through the production message pump with a real pending WM_PAINT.
        app.batch(None, false);
        app.refresh();
    }
    // Reattach only explicitly requested BetterShot cache entries during an upgrade.
    if !test {
        for arg in std::env::args().skip(1) {
            if let Some(id) = arg.strip_prefix("--resume=") {
                if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && id.len() <= 20 {
                    let path = app.root.join(format!("BetterShot-{id}.png"));
                    if !app.cards.iter().any(|c| c.path == path) {
                        if let Some(f) = Frame::load_cache(&path) {
                            app.cards.insert(0, Card::new(f, path, app.anchor));
                        }
                    }
                }
            }
        }
    }
    let keyfile = app.root.join("hotkey");
    let mut key = fs::read(&keyfile)
        .ok()
        .and_then(|v| v.first().copied())
        .filter(u8::is_ascii_uppercase)
        .unwrap_or(b'S');
    if !test && opts & GAME == 0 && !hot(owner, key) {
        warn("快捷键冲突，请在托盘左键菜单更换。")
    }
    if !test {
        AddClipboardFormatListener(owner);
    }
    let deadline = Instant::now();
    let mut seq = GetClipboardSequenceNumber();
    SetTimer(owner, 1, 15, None);
    let mut m: MSG = zeroed();
    let mut down: Option<(HWND, POINT, Instant)> = None;
    let mut space = native::Space::default();
    let mut space_preview: Option<HWND> = None;
    let mut click: Option<Instant> = None;
    let mut flick = false;
    let mut moved = false;
    let mut pending: Option<ClipRequest> = None;
    let mut recent = Recent::default();
    loop {
        // A low-priority WM_TIMER alone can miss a refresh when multiple cards repaint.
        let running = app.cards.iter().any(|c| c.transitioning);
        if running {
            let pending = PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0;
            if !pending || m.message == WM_TIMER {
                if DwmFlush() < 0 {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
                m = zeroed();
                m.hwnd = owner;
                m.message = WM_TIMER;
                m.wParam = 1;
            } else if m.message == WM_QUIT {
                break;
            }
        } else if GetMessageW(&mut m, null_mut(), 0, 0) <= 0 {
            break;
        }

        // These windows own their procedures, including their timers and keyboard input.
        let mut class = [0u16; 64];
        let n = GetClassNameW(m.hwnd, class.as_mut_ptr(), 64);
        if n > 0
            && matches!(
                String::from_utf16_lossy(&class[..n as usize]).as_str(),
                "BetterShot.Preview" | "BetterShot.Send"
            )
        {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            continue;
        }
        let h = m.hwnd;
        let msg = m.message;
        if test {
            assert!(deadline.elapsed().as_secs() < 4, "message loop starved");
            if app.cards.is_empty() {
                assert_eq!(app.closed.last().unwrap().len(), 2);
                fs::remove_dir_all(&app.root).unwrap();
                break;
            }
        }
        if msg == WM_APP + 12 && h == owner {
            app.animate = animations_enabled();
            continue;
        }
        if msg == WM_APP + 3 && h == owner {
            Shell_NotifyIconW(NIM_ADD, &tray);
            continue;
        }
        // Read the cursor at message time, not after an expensive redraw or modal loop.
        let p = if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg) {
            m.pt
        } else {
            cursor()
        };
        let mut idx = app.cards.iter().position(|c| c.h == h);
        // Exposed corners of the stack belong to the front image too.
        if !app.expanded
            && matches!(msg, WM_RBUTTONUP | WM_LBUTTONDBLCLK)
            && idx.is_some_and(|i| !app.cards[i].pin)
        {
            idx = app.cards.iter().position(|c| c.front).or(idx);
        }
        let mut action = 0;
        if msg == WM_CLIPBOARDUPDATE + 100 {
            let next = GetClipboardSequenceNumber();
            if next == seq {
                continue;
            }
            seq = next;
            pending = if app.g.opts & GAME == 0 {
                ClipRequest::new(next, p)
            } else {
                None
            };
        }
        if msg == WM_TIMER || msg == WM_CLIPBOARDUPDATE + 100 {
            if let Some(request) = pending.take() {
                if app.g.opts & GAME == 0
                    && request.valid(
                        GetClipboardSequenceNumber(),
                        GetClipboardOwner(),
                        Instant::now(),
                    )
                {
                    if let Some(f) = request.read() {
                        if recent.accept(&f, Instant::now()) {
                            app.add(f, request.point);
                        }
                    } else {
                        pending = Some(request);
                    }
                }
            }
            if msg != WM_TIMER {
                continue;
            }
            if let Some(target) = space_preview {
                if GetAsyncKeyState(VK_SPACE as _) >= 0 {
                    space_preview = None;
                    space.suspend(owner);
                    if let Some(c) = app
                        .cards
                        .iter_mut()
                        .find(|c| c.h == target && c.closing.is_none())
                    {
                        if !native::preview(&c.path, &c.f) {
                            c.zoom = !c.zoom;
                        }
                    }
                }
            }
            if app.cards.is_empty() {
                space.update(owner, preview::target_at_cursor());
                click = None;
                app.g.auto = false;
            }
            if app.cards.is_empty() && app.g.opts & CTRL == 0 {
                continue;
            }
            if let Some((target, _, _)) = down {
                if GetCapture() != target
                    || GetAsyncKeyState(VK_ESCAPE as _) < 0
                    || GetKeyState(VK_LBUTTON as _) >= 0
                {
                    if GetCapture() == target {
                        ReleaseCapture();
                    }
                    down = None;
                    flick = false;
                    moved = false;
                    app.g.moving = false;
                    for card in &mut app.cards {
                        card.shift = (0, 0);
                        card.hold = None;
                        InvalidateRect(card.h, std::ptr::null(), 0);
                        card.zoom = false;
                    }
                }
            }
            if click.is_some_and(|t| t.elapsed().as_millis() >= 120) {
                click = None;
                app.g.manual(app.expanded);
                app.expanded = !app.expanded;
                app.offset = 0;
                app.page = 0;
                app.refresh();
            }
            if !test && app.gestures(down.is_some() || click.is_some()) {
                space.suspend(owner);
                app.capture();
            }
            if !test {
                let hover = if app.g.full || app.g.opts & GAME != 0 || down.is_some() {
                    null_mut()
                } else {
                    app.g.hover
                };
                space.update(
                    owner,
                    if hover.is_null() {
                        preview::target_at_cursor()
                    } else {
                        hover
                    },
                );
            }
            app.tick();
            if let Some((h, _, t)) = down {
                if !moved
                    && !app.expanded
                    && app.page != 0
                    && t.elapsed().as_millis() >= 300
                    && app.cards.iter().any(|c| c.h == h && !c.pin)
                {
                    app.page = 0;
                    app.refresh();
                }
                if !moved && t.elapsed().as_millis() <= 520 {
                    InvalidateRect(h, std::ptr::null(), 0);
                }
                if !moved && !app.expanded && t.elapsed().as_millis() >= 500 {
                    if let Some(c) = app.cards.iter_mut().find(|c| c.h == h && !c.pin) {
                        c.hold = None;
                        ReleaseCapture();
                        down = None;
                        InvalidateRect(h, std::ptr::null(), 0);
                        app.drag_latest(h);
                    }
                }
                if !moved && app.expanded && t.elapsed().as_millis() >= 500 {
                    if let Some(c) = app.cards.iter_mut().find(|c| c.h == h && !c.pin) {
                        c.hold = None;
                        space.suspend(owner);
                        ReleaseCapture();
                        down = None;
                        c.zoom = !native::preview(&c.path, &c.f);
                        InvalidateRect(h, std::ptr::null(), 0);
                    }
                }
            }
            continue;
        }
        if msg == PAINT {
            if let Some(i) = idx {
                let badge = if !app.cards[i].pin
                    && app.cards[..i].iter().filter(|c| !c.pin).count() == app.page
                    && !app.expanded
                {
                    app.cards.iter().filter(|c| !c.pin).count()
                } else {
                    0
                };
                app.cards[i].paint(badge, app.page, None);
            }
            continue;
        }
        if matches!(
            msg,
            WM_RBUTTONUP | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_HOTKEY
        ) || msg == TRAY + 100
        {
            space.suspend(owner);
        }
        if msg == WM_HOTKEY && m.wParam == 2 {
            let hovered = WindowFromPoint(cursor());
            if hovered == preview::target_at_cursor() && !hovered.is_null() {
                space.suspend(owner);
                preview::close();
                continue;
            }
            idx = app
                .cards
                .iter()
                .position(|c| c.h == hovered && c.closing.is_none());
            if idx.is_none() || app.g.opts & GAME != 0 {
                continue;
            }
            if !app.expanded && !app.cards[idx.unwrap()].pin {
                idx = app.cards.iter().position(|c| c.front).or(idx);
            }
            space_preview = Some(app.cards[idx.unwrap()].h);
            continue;
        } else if msg == WM_HOTKEY && app.g.opts & GAME == 0 {
            action = 1
        } else if msg == TRAY + 100 {
            if m.lParam as u32 == WM_RBUTTONUP {
                action = 1
            }
            if m.lParam as u32 == WM_LBUTTONUP {
                let s = format!("选区截图      Ctrl + Shift + {}", key as char);
                action = menu(
                    owner,
                    &[
                        (1, &s),
                        (2, "更改截图快捷键"),
                        (0, ""),
                        (3, "选择保存文件夹…"),
                        (4, "打开保存文件夹"),
                        (25, "打开待保存截图目录"),
                        (0, ""),
                        (5, &option(app.g.opts, COPY, "自动拷贝")),
                        (16, &option(app.g.opts, HOVER, "悬停展开")),
                        (17, &option(app.g.opts, CTRL, "双击 Ctrl 截图")),
                        (18, &option(app.g.opts, GAME, "游戏模式")),
                        (19, &option(app.g.opts, START, "登录时启动")),
                        (0, ""),
                        (
                            6,
                            if app.hidden {
                                "显示全部截图"
                            } else {
                                "隐藏全部截图"
                            },
                        ),
                        (
                            7,
                            &format!(
                                "{}全部截图（{} 张）",
                                if app.expanded { "收起" } else { "展开" },
                                app.cards.iter().filter(|c| !c.pin).count()
                            ),
                        ),
                        (8, "关闭全部并保存"),
                        (9, &format!("恢复关闭的截图（{} 批）", app.closed.len())),
                        (0, ""),
                        (10, "退出并保存"),
                    ],
                );
            }
        } else if let Some(i) = idx {
            let stacked = !app.expanded && !app.cards[i].pin;
            let c = &mut app.cards[i];
            if c.closing.is_some() || c.arrival.is_some() {
                // Unvalidated WM_PAINT starves WM_TIMER. Suppress clicks only.
                DispatchMessageW(&m);
                continue;
            }
            match msg {
                WM_LBUTTONDBLCLK => {
                    click = None;
                    down = None;
                    action = 21;
                }
                WM_LBUTTONDOWN => {
                    click = None;
                    moved = false;
                    flick = false;
                    app.g.moving = false;
                    SetCapture(h);
                    let mut local = p;
                    c.local(&mut local);
                    let started = Instant::now();
                    c.hold = Some((local, started));
                    down = Some((h, p, started));
                }
                WM_MOUSEMOVE => {
                    if let Some((target, a, t)) = down {
                        if target != h {
                            continue;
                        }
                        let (dx, dy) = (p.x - a.x, p.y - a.y);
                        let scale = GetDpiForWindow(h).max(96) as f32 / 96.;
                        if !moved && (dx as f32).hypot(dy as f32) < 4. * scale {
                            continue;
                        }
                        c.hold = None;
                        InvalidateRect(h, std::ptr::null(), 0);
                        moved = true;
                        let elapsed = t.elapsed().as_millis();
                        let along = if app.corner & 1 == 0 { dx } else { -dx };
                        if c.pin {
                            c.x += dx as f32;
                            c.y += dy as f32;
                            down = Some((h, p, t));
                        } else if stacked && (app.g.moving || elapsed < 500) {
                            app.g.moving = true;
                            for card in &mut app.cards {
                                if !card.pin {
                                    card.shift = (dx, dy);
                                }
                            }
                        } else if !stacked && (flick || outward(along, dy, elapsed, scale)) {
                            flick = true;
                            c.shift = (
                                if app.corner & 1 == 0 {
                                    dx.max(0)
                                } else {
                                    dx.min(0)
                                },
                                0,
                            );
                        } else if stacked || elapsed >= 220 || along as f32 <= dy.abs() as f32 * 1.3
                        {
                            ReleaseCapture();
                            down = None;
                            c.zoom = false;
                            if stacked {
                                app.drag_latest(h);
                            } else if drag(h, &c.path, &c.f).is_err() {
                                warn("无法开始文件拖放");
                            }
                        }
                    }
                }
                WM_LBUTTONUP => {
                    c.hold = None;
                    InvalidateRect(h, std::ptr::null(), 0);
                    ReleaseCapture();
                    if let Some((_, a, t)) = down.take() {
                        let scale = GetDpiForWindow(h).max(96) as f32 / 96.;
                        let (dx, dy) = (p.x - a.x, p.y - a.y);
                        if c.pin && moved {
                            let r = area(p);
                            let (w, h) = pin_size(&c.f, r);
                            c.x = (c.x as i32).clamp(r.left, (r.right - w).max(r.left)) as f32;
                            c.y = (c.y as i32).clamp(r.top, (r.bottom - h).max(r.top)) as f32;
                        } else if app.g.moving {
                            app.g.moving = false;
                            app.g.manual(true);
                            let r = area(p);
                            let same = MonitorFromPoint(a, MONITOR_DEFAULTTONEAREST)
                                == MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
                            app.corner = snap(
                                app.corner,
                                dx,
                                dy,
                                if same { t.elapsed().as_millis() } else { 700 },
                                scale,
                                usize::from(p.x < (r.left + r.right) / 2)
                                    + 2 * usize::from(p.y < (r.top + r.bottom) / 2),
                            );
                            app.anchor = p;
                            let _ = fs::write(app.root.join("corner"), [app.corner as u8]);
                            for card in &mut app.cards {
                                if !card.pin {
                                    let mut bounds = zeroed();
                                    GetClientRect(card.h, &mut bounds);
                                    card.placement.release([
                                        card.x as i32 + dx,
                                        card.y as i32 + dy,
                                        bounds.right - 2 * PAD,
                                        bounds.bottom - 2 * PAD,
                                    ]);
                                    card.shift = (0, 0);
                                }
                            }
                        } else if flick
                            || (!stacked
                                && !c.pin
                                && outward(
                                    if app.corner & 1 == 0 { dx } else { -dx },
                                    dy,
                                    t.elapsed().as_millis(),
                                    scale,
                                ))
                        {
                            flick = false;
                            c.x += c.shift.0 as f32;
                            c.shift = (0, 0);
                            if (if app.corner & 1 == 0 { dx } else { -dx }) as f32 >= 45. * scale {
                                action = 24
                            }
                        } else if c.zoom {
                            c.zoom = false
                        } else if !moved && t.elapsed().as_millis() < 300 {
                            let mut pt = p;
                            ScreenToClient(h, &mut pt);
                            if c.share {
                                action = 20;
                                c.share = false;
                            } else if !stacked
                                && GetWindowLongPtrW(h, GWLP_USERDATA) == 1
                                && compositor::close_hit(pt.x - PAD, pt.y - PAD, scale)
                            {
                                action = 11
                            } else if stacked {
                                action = 7
                            } else if !c.pin {
                                click = Some(Instant::now());
                            }
                        }
                    }
                }
                WM_RBUTTONUP => {
                    action = menu(
                        owner,
                        &[
                            (26, "打开"),
                            (27, "在资源管理器中显示"),
                            (0, ""),
                            (12, "复制图片"),
                            (21, "标注…"),
                            (22, "识别文字并复制"),
                            (23, "与另一张对照"),
                            (20, "LocalSend 选择设备…"),
                            (13, "快速预览      空格"),
                            (14, if c.pin { "取消钉图" } else { "钉图" }),
                            (0, ""),
                            (11, "关闭并保存"),
                            (15, "移到回收站"),
                            (8, "关闭全部并保存"),
                            (9, &format!("恢复关闭的截图（{} 批）", app.closed.len())),
                        ],
                    )
                }
                WM_MOUSEWHEEL => {
                    let up = (m.wParam >> 16) as i16 > 0;
                    if GetAsyncKeyState(VK_CONTROL as _) < 0 {
                        c.alpha = if up {
                            c.alpha.saturating_add(16)
                        } else {
                            c.alpha.saturating_sub(16).max(48)
                        };
                        c.opacity = c.alpha;
                        InvalidateRect(h, std::ptr::null(), 0);
                    } else if stacked && down.is_none() {
                        app.flip(up);
                    } else if app.expanded && !c.pin {
                        app.offset = if up {
                            app.offset.saturating_sub(1)
                        } else {
                            (app.offset + 1).min(
                                app.cards
                                    .iter()
                                    .filter(|c| !c.pin)
                                    .count()
                                    .saturating_sub(1),
                            )
                        };
                    }
                }
                _ => {
                    DispatchMessageW(&m);
                }
            }
        } else {
            DispatchMessageW(&m);
        }
        match action {
            1 if app.g.opts & GAME == 0 => app.capture(),
            2 => {
                let k = menu(
                    owner,
                    &[
                        (83, "Ctrl + Shift + S"),
                        (65, "Ctrl + Shift + A"),
                        (81, "Ctrl + Shift + Q"),
                        (88, "Ctrl + Shift + X"),
                    ],
                ) as u8;
                if k != 0 {
                    UnregisterHotKey(owner, 1);
                    if app.g.opts & GAME != 0 || hot(owner, k) {
                        key = k;
                        let _ = fs::write(&keyfile, [key]);
                    } else {
                        hot(owner, key);
                        warn("快捷键已被占用");
                    }
                }
            }
            3 => {
                if let Some(path) = pick() {
                    if fs::write(
                        app.root.join("folder.txt"),
                        path.to_string_lossy().as_bytes(),
                    )
                    .is_ok()
                    {
                        app.dest = path
                    } else {
                        warn("保存目录设置失败，原路径未更改")
                    }
                }
            }
            4 => {
                if let Err(e) = open_folder(&app.dest) {
                    warn(&format!("无法打开保存目录 {}\n{e}", app.dest.display()));
                }
            }
            25 => {
                if let Err(e) = open_folder(&app.root) {
                    warn(&e.to_string());
                }
            }
            5 | 16..=19 => {
                let bit = match action {
                    5 => COPY,
                    16 => HOVER,
                    17 => CTRL,
                    18 => GAME,
                    _ => START,
                };
                if bit != START || startup(app.g.opts & START == 0) {
                    app.g.opts ^= bit;
                    let _ = fs::write(&prefs, [app.g.opts]);
                    if bit == HOVER {
                        app.g.manual(false);
                    }
                    if bit == GAME {
                        pending = None;
                        seq = GetClipboardSequenceNumber();
                        if app.g.opts & GAME != 0 {
                            UnregisterHotKey(owner, 1);
                        } else if !hot(owner, key) {
                            warn("快捷键被占用")
                        }
                    }
                } else {
                    warn("开机启动设置失败")
                }
            }
            20 => {
                localsend::show(&app.cards[idx.unwrap()].path);
            }
            6 => {
                app.hidden = !app.hidden;
                app.g.transit = Some(Instant::now());
            }
            7 => {
                app.g.manual(app.expanded);
                app.expanded = !app.expanded;
                app.offset = 0;
                app.page = 0;
                app.refresh();
            }
            8 => app.batch(None, false),
            9 => app.restore(),
            10 => {
                if app
                    .cards
                    .iter_mut()
                    .all(|c| c.closing.is_some() || c.save(&app.dest).is_ok())
                {
                    break;
                } else {
                    warn("保存失败，暂不退出");
                }
            }
            11 | 15 | 24 => {
                app.batch(idx, action == 15);
                let c = &mut app.cards[idx.unwrap()];
                c.slide = action == 24 && c.closing.is_some();
            }
            21 | 23 => {
                let i = idx.unwrap();
                if action == 23 && app.cards.len() < 2 {
                    warn("请先截取两张图片");
                    continue;
                }
                for c in &app.cards {
                    ShowWindow(c.h, SW_HIDE);
                }
                let card = &app.cards[i];
                if action == 23 {
                    let mut images = vec![&card.f];
                    images.extend(
                        app.cards
                            .iter()
                            .enumerate()
                            .filter(|(j, c)| *j != i && c.closing.is_none())
                            .map(|(_, c)| &c.f),
                    );
                    compare::show(&images, false);
                    continue;
                }
                let base = card.original.as_ref().unwrap_or(&card.f);
                if let Some((f, layers)) = editor::open(base, false, &card.layers) {
                    if let Ok(path) = stage_capture(&f, &app.root, &app.dest, millis()) {
                        let c = &mut app.cards[i];
                        if !c.saved {
                            let _ = fs::remove_file(&c.path);
                        }
                        c.saved = false;
                        c.backing = None;
                        c.path = path;
                        c.surface = None;
                        c.thumbnail = None;
                        c.expanded_pixels = None;
                        let old = std::mem::replace(&mut c.f, f);
                        c.original.get_or_insert(old);
                        c.layers = layers;
                        app.refresh();
                    } else {
                        warn("标注写入失败");
                    }
                }
            }
            22 => match editor::recognize(&app.cards[idx.unwrap()].f) {
                Ok(s) if !s.trim().is_empty() => {
                    editor::text_clipboard(owner, &s);
                    MessageBoxW(
                        owner,
                        wide(&s).as_ptr(),
                        w!("BetterShot · OCR"),
                        MB_OK | MB_TOPMOST,
                    );
                }
                Ok(_) => warn("未识别到文字"),
                Err(e) => warn(&format!("OCR 失败，请检查 Windows 语言包。{e}")),
            },
            26 | 27 => {
                if !file_action(&app.cards[idx.unwrap()].path, action == 27) {
                    warn("无法打开此截图，请检查文件是否仍然存在。");
                }
            }
            12 => app.cards[idx.unwrap()].f.copy(owner),
            13 => {
                let c = &mut app.cards[idx.unwrap()];
                space.suspend(owner);
                if !native::preview(&c.path, &c.f) {
                    c.zoom = !c.zoom;
                }
            }
            14 => app.toggle_pin(idx.unwrap()),
            _ => {}
        }
    }
    space.update(owner, null_mut());
    Shell_NotifyIconW(NIM_DELETE, &tray);
    UnregisterHotKey(owner, 1);
    RemoveClipboardFormatListener(owner);
    OleUninitialize();
}
fn sample() -> Frame {
    Frame {
        w: 320,
        h: 180,
        data: [80, 165, 240, 255].repeat(320 * 180),
    }
}
unsafe fn exercise_fold(a: &mut App) {
    use std::time::Duration;
    for n in 0..12 {
        let mut f = sample();
        for pixel in f.data.as_chunks_mut::<4>().0 {
            pixel[0] = n * 20;
        }
        a.add(f, cursor());
    }
    a.expanded = true;
    a.tick();
    let visible = a.cards.iter().filter(|c| IsWindowVisible(c.h) != 0).count();
    let mut timings = Vec::new();
    for expand in [false, true] {
        a.expanded = expand;
        let start = Instant::now();
        for i in 0..=20 {
            let t = Instant::now();
            a.tick_at(start + Duration::from_millis(16 * i));
            let us = t.elapsed().as_micros();
            if us > 12000 {
                eprintln!("slow tick expand={expand} step={i} us={us}");
            }
            timings.push(us);
            if i == 10 {
                for c in a.cards.iter().take(visible) {
                    assert!(IsWindowVisible(c.h) != 0 && c.transitioning);
                    let mut r = zeroed();
                    GetClientRect(c.h, &mut r);
                    let dpi = GetDpiForWindow(c.h).max(96) as f32 / 96.;
                    assert!(r.right - 2 * PAD > (86. * dpi).round() as i32);
                    assert!(r.right - 2 * PAD <= (220. * dpi).round() as i32);
                }
            }
        }
        assert_eq!(
            a.cards.iter().filter(|c| IsWindowVisible(c.h) != 0).count(),
            if expand { visible } else { 3 }
        );
    }
    let mut gaps = vec![];
    for expand in [false, true] {
        a.expanded = expand;
        a.tick();
        let mut last = Instant::now();
        while a.cards.iter().any(|c| c.transitioning) {
            DwmFlush();
            a.tick();
            let now = Instant::now();
            gaps.push(now.duration_since(last).as_micros());
            last = now;
        }
    }
    assert!(IsWindowVisible(a.cards[0].h) != 0);
    assert_eq!(a.cards[0].f.data[0], 220);
    gaps.sort_unstable();
    eprintln!(
        "real fold intervals n={} median={}us p95={}us max={}us",
        gaps.len(),
        gaps[gaps.len() / 2],
        gaps[gaps.len() * 95 / 100],
        gaps.last().unwrap()
    );
    timings.sort_unstable();
    eprintln!(
        "fold visible={visible} frames={} median={}us p95={}us max={}us",
        timings.len(),
        timings[21],
        timings[39],
        timings[41]
    );
    for c in a.cards.drain(..) {
        DestroyWindow(c.h);
        fs::remove_file(&c.path).unwrap();
    }
}
unsafe fn smoke(a: &mut App) {
    assert_eq!(menu(a.owner, &[(1, "选区截图"), (0, ""), (2, "退出")]), 0);
    assert!(select(true, true).is_none());
    let (crop, _) = select(true, false).unwrap();
    assert_eq!((crop.w, crop.h), (100, 60));
    let check = a.root.join("crop-check.png");
    crop.save(&check).unwrap();
    let png = Frame::load_cache(&check).unwrap();
    for (n, px) in png.data.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(px, &[(n % 100 + 10) as u8, (n / 100 + 10) as u8, 177, 255]);
    }
    fs::remove_file(check).unwrap();
    drop(crop);
    editor::check();
    a.dest = a.root.join("saved");
    fs::create_dir_all(&a.dest).unwrap();
    let reserved = a.dest.join("BetterShot-1.png");
    fs::write(&reserved, b"reserved").unwrap();
    let f = sample();
    let first = stage_capture(&f, &a.root, &a.dest, 1).unwrap();
    let second = stage_capture(&f, &a.root, &a.dest, 1).unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(&reserved).unwrap(), b"reserved");
    for path in [first, second, reserved] {
        fs::remove_file(path).unwrap();
    }
    let fg = GetForegroundWindow();
    exercise_fold(a);
    let mut portrait = sample();
    std::mem::swap(&mut portrait.w, &mut portrait.h);
    a.add(portrait, cursor());
    a.add(sample(), cursor());
    a.tick();
    assert_eq!(a.cards.len(), 2);
    assert!(a.cards[0].surface.is_some());
    for c in &a.cards {
        let obj = data_object(&c.path).unwrap();
        drag_image(c.h, &c.f, &obj).unwrap();
    }
    assert_eq!(GetClassLongW(a.cards[0].h, GCL_STYLE) & CS_DROPSHADOW, 0);
    assert_eq!(
        Frame::load_cache(&a.cards[0].path).unwrap().data,
        a.cards[0].f.data
    );
    assert!(IsWindowVisible(a.cards[0].h) != 0);
    assert_eq!(fg, GetForegroundWindow());
    a.expanded = true;
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    assert_ne!(a.cards[0].y, a.cards[1].y);
    let newest = a.cards[0].h;
    a.toggle_pin(0);
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    let mut pin: RECT = zeroed();
    let mut ordinary: RECT = zeroed();
    GetWindowRect(newest, &mut pin);
    GetWindowRect(a.cards[1].h, &mut ordinary);
    assert!(
        pin.right <= ordinary.left
            || pin.bottom <= ordinary.top
            || pin.left >= ordinary.right
            || pin.top >= ordinary.bottom
    );
    a.toggle_pin(0);
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    let mut upper: RECT = zeroed();
    let mut lower: RECT = zeroed();
    GetWindowRect(newest, &mut lower);
    GetWindowRect(a.cards[1].h, &mut upper);
    assert!(lower.bottom <= upper.top + 2 * PAD || lower.right <= upper.left + 2 * PAD);
    a.expanded = false;
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    GetWindowRect(newest, &mut lower);
    GetWindowRect(a.cards[1].h, &mut upper);
    let dpi = GetDpiForWindow(newest).max(96) as f32 / 96.;
    assert_eq!(
        lower.right - lower.left - 2 * PAD,
        (86. * dpi).round() as i32
    );
    assert_eq!(
        lower.bottom - lower.top - 2 * PAD,
        (66. * dpi).round() as i32
    );
    assert_eq!(lower.left - upper.left, (5. * dpi).round() as i32);
    a.flip(false);
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    assert_eq!(a.page, 1);
    GetWindowRect(a.cards[1].h, &mut upper);
    assert_eq!(upper.left, lower.left);
    a.flip(false);
    a.tick();
    assert!(a.cards[0].front);
    assert!(!a.cards[1].front);
    assert_eq!(a.page, 0);
    assert_eq!(a.cards[0].h, newest);
    a.expanded = true;
    a.tick();
    a.tick_at(Instant::now() + std::time::Duration::from_millis(400));
    a.animate = false;
    a.expanded = false;
    a.tick();
    GetWindowRect(newest, &mut lower);
    assert_eq!(
        lower.right - lower.left - 2 * PAD,
        (86. * dpi).round() as i32
    );
    a.expanded = true;
    a.tick();
    GetWindowRect(newest, &mut lower);
    assert_eq!(
        lower.right - lower.left - 2 * PAD,
        (220. * dpi).min(320.).round() as i32
    );
    a.animate = true;
    a.batch(None, false);
    for _ in 0..35 {
        a.tick();
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    assert_eq!(a.closed.len(), 1);
    assert_eq!(a.closed[0].len(), 2);
    assert_eq!(fs::read_dir(&a.dest).unwrap().count(), 2);
    for path in &a.closed[0] {
        assert!(path.is_file());
    }
    let newest_path = a.closed[0][1].clone();
    a.restore();
    assert_eq!(a.cards[0].backing.as_ref(), Some(&newest_path));
    assert!(a.cards[0].path.starts_with(&a.root) && !a.cards[0].path.starts_with(&a.dest));
    let newest = a.cards[0].h;
    a.tick();
    assert_eq!(a.cards.len(), 2);
    assert_ne!(IsWindowVisible(a.cards[0].h), 0);
    a.hidden = true;
    a.g.transit = Some(Instant::now());
    a.tick();
    a.g.transit = None;
    a.tick();
    assert_eq!(IsWindowVisible(newest), 0);
    a.hidden = false;
    a.tick();
    assert_ne!(IsWindowVisible(newest), 0);
    a.g.opts = GAME;
    a.tick();
    assert_eq!(IsWindowVisible(newest), 0);
    a.g.opts = 0;
    if std::env::args().any(|s| s == "--test-recycle") {
        let path = a.root.join("BetterShot-recycle-smoke.png");
        sample().save(&path).unwrap();
        recycle(&path).unwrap();
        assert!(!path.exists());
    }
    for _ in 0..2 {
        a.batch(Some(0), false);
        for c in &mut a.cards {
            if let Some((t, _)) = &mut c.closing {
                *t -= std::time::Duration::from_secs(1);
            }
        }
        a.tick();
    }
    assert_eq!(a.closed.len(), 2);
    a.restore();
    a.restore();
    assert_eq!(a.cards.len(), 2);
    assert_eq!(a.cards[0].backing.as_ref(), Some(&newest_path));
    assert_eq!(fs::read_dir(&a.dest).unwrap().count(), 2);
    let mut collision = Card::new(sample(), a.root.join("duplicate.png"), cursor());
    fs::write(&collision.path, b"new").unwrap();
    fs::write(a.dest.join("duplicate.png"), b"existing").unwrap();
    assert!(collision.save(&a.dest).is_err());
    assert_eq!(fs::read(a.dest.join("duplicate.png")).unwrap(), b"existing");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overflow_keeps_newest_end() {
        let sizes = [(220, 124, 36, 46); 10];
        assert_eq!(visible_start(&sizes, 600, 400), 6);
        assert_eq!(visible_start(&sizes, 1600, 900), 0);
    }
    #[test]
    fn stack_keeps_orientation_in_every_corner() {
        for dpi in [1., 1.25, 1.5, 2.] {
            for corner in 0..4 {
                for count in 1..=5 {
                    let position = |depth| {
                        let (x, y) = stack_insets(corner, count, depth, dpi);
                        let px = |n: f32| (n * dpi).round() as i32;
                        (
                            if corner & 1 != 0 {
                                x
                            } else {
                                px(106.) - px(86.) - x
                            },
                            if corner & 2 != 0 {
                                y
                            } else {
                                px(90.) - px(66.) - y
                            },
                        )
                    };
                    let (x, y) = position(0);
                    assert_eq!(x, (count.min(3) as f32 * 5. * dpi).round() as i32);
                    if count > 1 {
                        let gap = (5. * dpi).round() as i32;
                        assert_eq!(position(1), (x - gap, y + gap));
                    }
                }
            }
        }
    }
    #[test]
    fn directions() {
        assert!(!outward(24, 0, 55, 1.));
        assert!(!outward(50, 45, 80, 1.));
        assert!(!outward(50, 0, 400, 1.));
        assert!(outward(46, 3, 80, 1.));
        assert!(!outward(50, 0, 50, 1.5));
        assert_eq!(snap(0, -55, 2, 150, 1., 0), 1);
        assert_eq!(snap(1, 0, -90, 140, 1., 1), 3);
        assert_eq!(snap(1, 80, 0, 800, 1., 1), 1);
    }
    #[test]
    fn sources() {
        assert!(!snipper("paint.exe"));
        assert!(!snipper("fakeSnippingTool.exe"));
        assert!(snipper("C:\\Apps\\SnippingTool.exe"));
    }
    #[test]
    fn pixels() {
        let f = sample().crop(rect(3, 6, 9, 8));
        assert_eq!(f.data.len(), 288);
        assert_eq!(f.w, 9);
    }
}
