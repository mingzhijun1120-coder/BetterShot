use super::*;
#[derive(Clone)]
enum Layer {
    Block(RECT),
    Text(i32, i32, String),
    Box(RECT),
}
impl Layer {
    fn bounds(&self) -> RECT {
        match self {
            Self::Text(x, y, t) => rect(*x, *y, (t.chars().count().max(1) * 32) as i32, 38),
            Self::Block(r) | Self::Box(r) => *r,
        }
    }
    fn shift(&mut self, dx: i32, dy: i32) {
        match self {
            Self::Text(x, y, _) => {
                *x += dx;
                *y += dy
            }
            Self::Block(r) | Self::Box(r) => {
                r.left += dx;
                r.top += dy;
                r.right += dx;
                r.bottom += dy
            }
        }
    }
}
fn mosaic(f: &mut Frame, r: RECT) {
    for y in (r.top.max(0)..r.bottom.min(f.h)).step_by(14) {
        for x in (r.left.max(0)..r.right.min(f.w)).step_by(14) {
            let right = (x + 14).min(r.right).min(f.w);
            let bottom = (y + 14).min(r.bottom).min(f.h);
            let mut sum = [0u32; 3];
            for j in y..bottom {
                for i in x..right {
                    let n = ((j * f.w + i) * 4) as usize;
                    for (s, b) in sum.iter_mut().zip(&f.data[n..n + 3]) {
                        *s += *b as u32;
                    }
                }
            }
            let rgb = sum.map(|s| (s / ((right - x) * (bottom - y)) as u32) as u8);
            for j in y..bottom {
                for i in x..right {
                    let n = ((j * f.w + i) * 4) as usize;
                    f.data[n..n + 3].copy_from_slice(&rgb);
                }
            }
        }
    }
}
unsafe fn render(base: &Frame, layers: &[Layer]) -> Frame {
    let mut f = base.clone();
    for l in layers {
        if let Layer::Block(r) = l {
            mosaic(&mut f, *r)
        }
    }
    let dc = CreateCompatibleDC(null_mut());
    let mut ptr = null_mut();
    let bmp = CreateDIBSection(dc, &f.info(), DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
    if bmp.is_null() {
        DeleteDC(dc);
        return f;
    }
    let old = SelectObject(dc, bmp);
    std::ptr::copy_nonoverlapping(f.data.as_ptr(), ptr.cast(), f.data.len());
    let font = CreateFontW(
        -32,
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        w!("Microsoft YaHei UI"),
    );
    let prev = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, 0x3030ed);
    let brush = CreateSolidBrush(0x3030ed);
    for l in layers {
        match l {
            Layer::Text(x, y, t) => {
                let s = wide(t);
                TextOutW(dc, *x, *y, s.as_ptr(), s.len() as i32 - 1);
            }
            Layer::Box(r) => {
                let mut b = *r;
                for _ in 0..4 {
                    FrameRect(dc, &b, brush);
                    InflateRect(&mut b, -1, -1);
                }
            }
            _ => {}
        }
    }
    GdiFlush();
    std::ptr::copy_nonoverlapping(ptr.cast(), f.data.as_mut_ptr(), f.data.len());
    SelectObject(dc, prev);
    DeleteObject(font);
    DeleteObject(brush);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    f
}
unsafe fn fit(f: &Frame, r: RECT) -> RECT {
    let k = ((r.right - r.left) as f32 / f.w as f32).min((r.bottom - r.top) as f32 / f.h as f32);
    let w = (f.w as f32 * k) as i32;
    let h = (f.h as f32 * k) as i32;
    rect(
        (r.left + r.right - w) / 2,
        (r.top + r.bottom - h) / 2,
        w.max(1),
        h.max(1),
    )
}
unsafe fn read_edit(edit: HWND, layers: &mut [Layer], active: &mut Option<usize>) {
    if let Some(i) = active.take() {
        let mut buf = vec![0; GetWindowTextLengthW(edit) as usize + 1];
        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
        if let Layer::Text(_, _, s) = &mut layers[i] {
            *s = String::from_utf16_lossy(&buf[..n as usize])
        }
        ShowWindow(edit, SW_HIDE);
    }
}
pub unsafe fn open(base: &Frame, other: Option<&Frame>, test: bool) -> Option<Frame> {
    let a = area(cursor());
    let (w, h) = (a.right - a.left - 64, a.bottom - a.top - 64);
    let win = window(0);
    SetWindowPos(
        win,
        HWND_TOPMOST,
        a.left + 32,
        a.top + 32,
        w,
        h,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(win);
    SetFocus(win);
    let edit = CreateWindowExW(
        0,
        w!("EDIT"),
        w!(""),
        WS_CHILD | WS_BORDER | ES_AUTOHSCROLL as u32,
        0,
        0,
        350,
        34,
        win,
        null_mut(),
        GetModuleHandleW(std::ptr::null()),
        null_mut(),
    );
    let mut layers: Vec<Layer> = vec![];
    let mut history = vec![];
    let mut mode = 0;
    let mut active = None;
    let mut start: Option<(POINT, Option<Layer>)> = None;
    let mut m: MSG = zeroed();
    let viewport = fit(
        base,
        rect(
            12,
            58,
            if other.is_some() { w / 2 - 20 } else { w - 24 },
            h - 70,
        ),
    );
    let mut preview = base.clone();
    let mut dirty = true;
    if test {
        PostMessageW(
            win,
            WM_LBUTTONDOWN,
            1,
            (((viewport.top + 4) << 16) | (viewport.left + 4)) as isize,
        );
        PostMessageW(
            win,
            WM_LBUTTONUP,
            0,
            (((viewport.top + 70) << 16) | (viewport.left + 100)) as isize,
        );
        PostMessageW(win, WM_LBUTTONDOWN, 1, 460 | (20 << 16));
    }
    let result = loop {
        if dirty {
            let dc = GetDC(win);
            let back = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(back, bmp);
            fill(back, rect(0, 0, w, h), 0xf7f6f5);
            preview.draw(back, viewport);
            if let Some(right) = other {
                let v = fit(right, rect(w / 2 + 8, 58, w / 2 - 20, h - 70));
                right.draw(back, v);
                label(
                    back,
                    rect(0, 0, w, 48),
                    "双图对照     ·     单击或 Esc 返回",
                    0x403020,
                );
            } else {
                for (i, s) in ["矩形", "马赛克", "文字", "移动", "撤销", "完成", "取消"]
                    .iter()
                    .enumerate()
                {
                    let r = rect(10 + i as i32 * 88, 8, 84, 36);
                    fill(back, r, if mode == i { 0xffdfbf } else { 0xffffff });
                    label(back, r, s, 0x49321e);
                }
                label(
                    back,
                    rect(640, 8, w - 650, 36),
                    "文字模式单击可重编 · Enter 确认 · Ctrl+Z 撤销",
                    0x605650,
                );
            }
            BitBlt(dc, 0, 0, w, h, back, 0, 0, SRCCOPY);
            SelectObject(back, old);
            DeleteObject(bmp);
            DeleteDC(back);
            ReleaseDC(win, dc);
            dirty = false;
            if active.is_some() {
                InvalidateRect(edit, std::ptr::null(), 1);
            }
        }
        if GetMessageW(&mut m, win, 0, 0) <= 0
            || m.message == WM_CLOSE + 100
            || m.message == WM_KEYDOWN && m.wParam == 27
        {
            break None;
        }
        if m.message == WM_KEYDOWN && m.wParam == 13 && active.is_some() {
            read_edit(edit, &mut layers, &mut active);
            SetFocus(win);
            preview = render(base, &layers);
            dirty = true;
            continue;
        }
        if m.hwnd == edit {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            continue;
        }
        let pt = POINT {
            x: m.lParam as i16 as i32,
            y: (m.lParam >> 16) as i16 as i32,
        };
        let p = POINT {
            x: ((pt.x - viewport.left) as i64 * base.w as i64
                / (viewport.right - viewport.left) as i64)
                .clamp(0, base.w as i64) as i32,
            y: ((pt.y - viewport.top) as i64 * base.h as i64
                / (viewport.bottom - viewport.top) as i64)
                .clamp(0, base.h as i64) as i32,
        };
        let undo =
            m.message == WM_KEYDOWN && m.wParam == 90 && GetAsyncKeyState(VK_CONTROL as _) < 0;
        if undo || m.message == WM_LBUTTONDOWN {
            if other.is_some() {
                break None;
            }
            read_edit(edit, &mut layers, &mut active);
            SetFocus(win);
            let button = if undo {
                4
            } else if pt.y < 50 {
                (pt.x - 10) / 88
            } else {
                -1
            };
            match button {
                0..=3 => mode = button as usize,
                4 => {
                    if let Some(old) = history.pop() {
                        layers = old;
                    }
                    start = None;
                    ReleaseCapture();
                }
                5 => break Some(render(base, &layers)),
                6 => break None,
                _ if PtInRect(&viewport, pt) != 0 => {
                    let hit = layers.iter().rposition(|l| PtInRect(&l.bounds(), p) != 0);
                    history.push(layers.clone());
                    if mode == 2 {
                        let i = hit
                            .filter(|i| matches!(layers[*i], Layer::Text(..)))
                            .unwrap_or_else(|| {
                                layers.push(Layer::Text(p.x, p.y, String::new()));
                                layers.len() - 1
                            });
                        if let Layer::Text(_, _, s) = &layers[i] {
                            SetWindowTextW(edit, wide(s).as_ptr());
                        }
                        SetWindowPos(
                            edit,
                            HWND_TOP,
                            pt.x.min(w - 360),
                            pt.y.min(h - 40),
                            350,
                            34,
                            SWP_SHOWWINDOW,
                        );
                        SetFocus(edit);
                        active = Some(i);
                    } else if mode == 3 {
                        if let Some(i) = hit {
                            let l = layers.remove(i);
                            layers.push(l.clone());
                            start = Some((p, Some(l)));
                            SetCapture(win);
                        }
                    } else {
                        start = Some((p, None));
                        SetCapture(win);
                        let r = rect(p.x, p.y, 1, 1);
                        layers.push(if mode == 0 {
                            Layer::Box(r)
                        } else {
                            Layer::Block(r)
                        });
                    }
                }
                _ => {}
            }
            preview = render(base, &layers);
            dirty = true;
        } else if matches!(m.message, WM_MOUSEMOVE | WM_LBUTTONUP) && start.is_some() {
            let (a, layer) = start.as_ref().unwrap();
            let r = rect(
                a.x.min(p.x),
                a.y.min(p.y),
                (a.x - p.x).abs(),
                (a.y - p.y).abs(),
            );
            *layers.last_mut().unwrap() = if let Some(mut l) = layer.clone() {
                l.shift(p.x - a.x, p.y - a.y);
                l
            } else if mode == 0 {
                Layer::Box(r)
            } else {
                Layer::Block(r)
            };
            if m.message == WM_LBUTTONUP {
                ReleaseCapture();
                start = None
            }
            preview = render(base, &layers);
            dirty = true;
        } else if m.message == PAINT {
            dirty = true
        } else {
            DispatchMessageW(&m);
        }
    };
    DestroyWindow(win);
    result
}
pub fn recognize(f: &Frame) -> windows::core::Result<String> {
    use windows::{
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };
    let writer = DataWriter::new()?;
    writer.WriteBytes(&f.data)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        f.w,
        f.h,
    )?;
    Ok(OcrEngine::TryCreateFromUserProfileLanguages()?
        .RecognizeAsync(&bmp)?
        .get()?
        .Text()?
        .to_string())
}
pub unsafe fn text_clipboard(h: HWND, s: &str) {
    let bytes = wide(s);
    let m = GlobalAlloc(GMEM_MOVEABLE, bytes.len() * 2);
    let ptr = GlobalLock(m);
    if !ptr.is_null() {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
        GlobalUnlock(m);
        if OpenClipboard(h) != 0 {
            EmptyClipboard();
            let ok = SetClipboardData(13, m);
            CloseClipboard();
            if !ok.is_null() {
                return;
            }
        }
    }
    GlobalFree(m);
    warn("写入剪贴板失败")
}
pub unsafe fn check() {
    let mut f = sample();
    f.data.fill(255);
    let img = render(
        &f,
        &[
            Layer::Text(10, 10, "BetterShot".into()),
            Layer::Box(rect(5, 5, 250, 75)),
        ],
    );
    assert_ne!(img.data, f.data);
    let result = recognize(&img);
    assert_eq!(result.unwrap(), "BetterShot");
    assert_ne!(open(&f, None, true).unwrap().data, f.data);
    assert!(open(&f, Some(&img), true).is_none());
}
#[test]
fn blur() {
    let mut f = sample();
    f.data[0] = 0;
    mosaic(&mut f, rect(0, 0, 2, 2));
    assert_eq!(f.data[0], 60);
    assert_eq!(f.data[8], 80);
}
