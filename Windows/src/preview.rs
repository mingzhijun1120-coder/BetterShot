use super::*;
use std::cell::Cell;

thread_local! { static VIEW: Cell<HWND> = const { Cell::new(null_mut()) }; }
struct View {
    path: PathBuf,
    frame: Frame,
    zoom: f32,
    pan: (i32, i32),
    drag: Option<(POINT, (i32, i32))>,
}

fn fit(w: i32, h: i32, aw: i32, ah: i32, zoom: f32, pan: (i32, i32)) -> RECT {
    let scale = (aw as f32 / w as f32).min(ah as f32 / h as f32) * zoom;
    let (dw, dh) = (
        (w as f32 * scale).round().max(1.) as i32,
        (h as f32 * scale).round().max(1.) as i32,
    );
    rect((aw - dw) / 2 + pan.0, (ah - dh) / 2 + pan.1, dw, dh)
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut View;
    match m {
        WM_NCCREATE => {
            let p = (*(b as *const CREATESTRUCTW)).lpCreateParams as *mut View;
            SetWindowLongPtrW(h, GWLP_USERDATA, p as isize);
            1
        }
        WM_NCDESTROY => {
            if !p.is_null() {
                drop(Box::from_raw(p));
            }
            VIEW.with(|v| {
                if v.get() == h {
                    v.set(null_mut());
                }
            });
            DefWindowProcW(h, m, a, b)
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            fill(dc, r, 0x242424);
            if let Some(v) = p.as_ref() {
                v.frame.draw(
                    dc,
                    fit(v.frame.w, v.frame.h, r.right, r.bottom, v.zoom, v.pan),
                );
            }
            EndPaint(h, &ps);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_LBUTTONDBLCLK => {
            let ex = GetWindowLongW(h, GWL_EXSTYLE);
            SetWindowLongW(h, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE as i32));
            SetForegroundWindow(h);
            SetFocus(h);
            0
        }
        WM_RBUTTONUP => {
            DestroyWindow(h);
            0
        }
        WM_KEYDOWN if a == 27 || a == 32 => {
            DestroyWindow(h);
            0
        }
        WM_LBUTTONDOWN => {
            if let Some(v) = p.as_mut() {
                v.drag = Some((cursor(), v.pan));
                SetCapture(h);
            }
            0
        }
        WM_MOUSEMOVE => {
            if let Some(v) = p.as_mut() {
                if let Some((start, pan)) = v.drag {
                    let at = cursor();
                    v.pan = (pan.0 + at.x - start.x, pan.1 + at.y - start.y);
                    InvalidateRect(h, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            if let Some(v) = p.as_mut() {
                v.drag = None;
            }
            if m == WM_LBUTTONUP {
                ReleaseCapture();
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(v) = p.as_mut() {
                let delta = ((a >> 16) as i16) as f32;
                v.zoom = (v.zoom * 1.2_f32.powf(delta / 120.)).clamp(0.25, 8.);
                if (v.zoom - 1.).abs() < 0.08 {
                    v.zoom = 1.;
                    v.pan = (0, 0);
                }
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
pub unsafe fn preview_foreground() -> bool {
    VIEW.with(|v| !v.get().is_null() && v.get() == GetForegroundWindow())
}
pub fn preview(path: &Path, frame: &Frame) -> bool {
    unsafe {
        let existing = VIEW.with(Cell::get);
        if !existing.is_null() && IsWindow(existing) != 0 {
            let p = GetWindowLongPtrW(existing, GWLP_USERDATA) as *mut View;
            if !p.is_null() && (*p).path == path {
                DestroyWindow(existing);
                return true;
            }
            DestroyWindow(existing);
        }
        let module = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = zeroed();
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = module;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = w!("BetterShot.Preview");
        RegisterClassW(&wc);
        let work = area(cursor());
        let aw = ((work.right - work.left) * 3 / 4).max(1);
        let ah = ((work.bottom - work.top) * 3 / 4).max(1);
        let scale = (aw as f32 / frame.w as f32)
            .min(ah as f32 / frame.h as f32)
            .min(1.);
        let width = (frame.w as f32 * scale).round().max(1.) as i32;
        let height = (frame.h as f32 * scale).round().max(1.) as i32;
        let v = Box::into_raw(Box::new(View {
            path: path.to_owned(),
            frame: frame.clone(),
            zoom: 1.,
            pan: (0, 0),
            drag: None,
        }));
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("BetterShot.Preview"),
            w!("BetterShot · 预览"),
            WS_POPUP,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            v.cast(),
        );
        if h.is_null() {
            // WM_NCDESTROY owns the allocation once WM_NCCREATE has run.
            return false;
        }
        VIEW.with(|v| v.set(h));
        let radius = (GetDpiForWindow(h).max(96) as i32 * 12 / 96).max(1);
        SetWindowRgn(
            h,
            CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius),
            0,
        );
        ShowWindow(h, SW_SHOWNOACTIVATE);
        UpdateWindow(h);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_aspect() {
        let r = fit(1920, 1080, 800, 600, 1., (0, 0));
        assert_eq!((r.right - r.left, r.bottom - r.top), (800, 450));
        let r = fit(100, 200, 800, 600, 2., (0, 0));
        assert_eq!((r.right - r.left, r.bottom - r.top), (600, 1200));
    }
}

pub fn target_at_cursor() -> HWND {
    unsafe {
        VIEW.with(|v| {
            let h = v.get();
            if !h.is_null() && WindowFromPoint(cursor()) == h {
                h
            } else {
                null_mut()
            }
        })
    }
}
pub fn close() {
    unsafe {
        VIEW.with(|v| {
            let h = v.get();
            if !h.is_null() {
                DestroyWindow(h);
            }
        });
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;
    #[test]
    fn preview_opens_updates_and_closes() {
        let f = sample();
        let p = Path::new("synthetic.png");
        assert!(preview(p, &f));
        let h = VIEW.with(Cell::get);
        unsafe {
            assert_ne!(IsWindowVisible(h), 0);
            SendMessageW(h, WM_MOUSEWHEEL, (120usize) << 16, 0);
            let v = &*(GetWindowLongPtrW(h, GWLP_USERDATA) as *const View);
            assert!(v.zoom > 1.);
        }
        assert!(preview(p, &f));
        assert!(VIEW.with(Cell::get).is_null());
    }
}
