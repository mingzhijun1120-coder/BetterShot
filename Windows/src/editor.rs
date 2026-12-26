use super::*;
#[derive(Clone)]
pub struct Layer {
    shape: Shape,
    color: u32,
    width: i32,
}
#[derive(Clone)]
enum Shape {
    Oval(RECT),
    Mask(RECT),
    Line(POINT, POINT, bool),
    Pen(Vec<POINT>),
    Block(RECT),
    Text(i32, i32, String),
    Box(RECT),
}
impl Shape {
    fn bounds(&self) -> RECT {
        match self {
            Self::Text(x, y, t) => rect(*x, *y, (t.chars().count().max(1) * 32) as i32, 38),
            Self::Block(r) | Self::Box(r) | Self::Oval(r) | Self::Mask(r) => *r,
            Self::Line(a, b, _) => rect(
                a.x.min(b.x) - 5,
                a.y.min(b.y) - 5,
                (a.x - b.x).abs() + 10,
                (a.y - b.y).abs() + 10,
            ),
            Self::Pen(v) => {
                let mut r = rect(v[0].x - 5, v[0].y - 5, 10, 10);
                for p in v {
                    r.left = r.left.min(p.x - 5);
                    r.top = r.top.min(p.y - 5);
                    r.right = r.right.max(p.x + 5);
                    r.bottom = r.bottom.max(p.y + 5);
                }
                r
            }
        }
    }
    fn shift(&mut self, dx: i32, dy: i32) {
        match self {
            Self::Text(x, y, _) => {
                *x += dx;
                *y += dy
            }
            Self::Line(a, b, _) => {
                a.x += dx;
                a.y += dy;
                b.x += dx;
                b.y += dy;
            }
            Self::Pen(v) => {
                for p in v {
                    p.x += dx;
                    p.y += dy;
                }
            }
            Self::Block(r) | Self::Box(r) | Self::Mask(r) | Self::Oval(r) => {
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
        if let Shape::Block(r) = &l.shape {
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
    let prev_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
    for l in layers {
        SetTextColor(dc, l.color);
        let brush = CreateSolidBrush(l.color);
        let pen = CreatePen(PS_SOLID, l.width, l.color);
        let prev_pen = SelectObject(dc, pen);
        match &l.shape {
            Shape::Text(x, y, t) => {
                let s = wide(t);
                TextOutW(dc, *x, *y, s.as_ptr(), s.len() as i32 - 1);
            }
            Shape::Oval(r) => {
                Ellipse(dc, r.left, r.top, r.right, r.bottom);
            }
            Shape::Pen(v) => {
                Polyline(dc, v.as_ptr(), v.len() as i32);
            }
            Shape::Line(a, b, arrow) => {
                MoveToEx(dc, a.x, a.y, null_mut());
                LineTo(dc, b.x, b.y);
                if *arrow {
                    let angle = ((a.y - b.y) as f32).atan2((a.x - b.x) as f32);
                    for theta in [angle + 0.5, angle - 0.5] {
                        MoveToEx(dc, b.x, b.y, null_mut());
                        LineTo(
                            dc,
                            b.x + (18. * theta.cos()) as i32,
                            b.y + (18. * theta.sin()) as i32,
                        );
                    }
                }
            }
            Shape::Mask(r) => fill(dc, *r, 0x151515),
            Shape::Box(r) => {
                let mut b = *r;
                for _ in 0..l.width {
                    FrameRect(dc, &b, brush);
                    InflateRect(&mut b, -1, -1);
                }
            }
            _ => {}
        }
        SelectObject(dc, prev_pen);
        DeleteObject(pen);
        DeleteObject(brush);
    }
    SelectObject(dc, prev_brush);
    GdiFlush();
    std::ptr::copy_nonoverlapping(ptr.cast(), f.data.as_mut_ptr(), f.data.len());
    SelectObject(dc, prev);
    DeleteObject(font);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    f
}
unsafe fn fit(f: &Frame, r: RECT) -> RECT {
    let k = ((r.right - r.left) as f32 / f.w as f32).min((r.bottom - r.top) as f32 / f.h as f32);
    let k = k.min(1.);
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
        if let Shape::Text(_, _, s) = &mut layers[i].shape {
            *s = String::from_utf16_lossy(&buf[..n as usize])
        }
        ShowWindow(edit, SW_HIDE);
    }
}
const TOOLS: [(usize, &str); 15] = [
    (0, "矩形"),
    (7, "椭圆"),
    (8, "直线"),
    (9, "箭头"),
    (10, "画笔"),
    (2, "文字"),
    (1, "马赛克"),
    (11, "遮盖"),
    (3, "移动"),
    (12, "橡皮"),
    (13, "颜色"),
    (14, "粗细"),
    (4, "撤销"),
    (6, "取消"),
    (5, "完成"),
];
pub unsafe fn open(
    base: &Frame,
    other: Option<&Frame>,
    test: bool,
    initial: &[Layer],
) -> Option<(Frame, Vec<Layer>)> {
    let a = area(cursor());
    let win = window(0);
    SetWindowPos(
        win,
        HWND_TOPMOST,
        a.left + 16,
        a.top + 16,
        1,
        1,
        SWP_NOACTIVATE,
    );
    let dpi = GetDpiForWindow(win).max(96) as f32 / 96.;
    let px = |v: i32| (v as f32 * dpi).round() as i32;
    let maxw = ((a.right - a.left) as f32 * 0.78) as i32;
    let maxh = ((a.bottom - a.top) as f32 * 0.78) as i32;
    let w = if other.is_some() {
        maxw
    } else {
        (base.w + px(32)).max(px(840)).min(maxw)
    };
    let cols = if w < px(750) { 8 } else { 15 };
    let row = px(46);
    let bar = if cols == 8 { 2 * row } else { row };
    let slot = (w - px(16)) / cols;
    let button = |i: i32| {
        rect(
            px(8) + i % cols * slot,
            px(7) + i / cols * row,
            slot - px(2),
            px(32),
        )
    };
    let h = if other.is_some() {
        maxh
    } else {
        (base.h + bar + px(32)).max(px(268) + bar).min(maxh)
    };
    SetWindowPos(
        win,
        HWND_TOPMOST,
        (a.left + a.right - w) / 2,
        (a.top + a.bottom - h) / 2,
        w,
        h,
        SWP_SHOWWINDOW,
    );
    SetWindowRgn(
        win,
        CreateRoundRectRgn(0, 0, w + 1, h + 1, px(22), px(22)),
        1,
    );
    let ui = CreateFontW(
        -px(14),
        0,
        0,
        0,
        500,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w!("Microsoft YaHei UI"),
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
    SendMessageW(edit, WM_SETFONT, ui as usize, 1);
    let mut layers = initial.to_vec();
    let mut history = vec![];
    let mut mode = 0;
    let mut width = 4;
    let mut color = 0x3030ed;
    let mut active = None;
    let mut start: Option<(POINT, Option<Layer>)> = None;
    let mut m: MSG = zeroed();
    let viewport = fit(
        base,
        rect(
            12,
            bar + 12,
            if other.is_some() { w / 2 - 20 } else { w - 24 },
            h - bar - 24,
        ),
    );
    let mut preview = render(base, &layers);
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
        let b = button(14);
        PostMessageW(
            win,
            WM_LBUTTONDOWN,
            1,
            ((b.left + 3) | ((b.top + 3) << 16)) as isize,
        );
    }
    let result = loop {
        if dirty {
            let dc = GetDC(win);
            let back = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(back, bmp);
            let old_ui = SelectObject(back, ui);
            fill(back, rect(0, 0, w, h), 0xf4f3f2);
            fill(back, rect(0, 0, w, bar), 0xfdfdfd);
            preview.draw(back, viewport);
            if let Some(right) = other {
                let v = fit(right, rect(w / 2 + 8, bar + 12, w / 2 - 20, h - bar - 24));
                right.draw(back, v);
                label(
                    back,
                    rect(0, 0, w, 48),
                    "双图对照     ·     单击或 Esc 返回",
                    0x403020,
                );
            } else {
                for (i, &(tool, caption)) in TOOLS.iter().enumerate() {
                    let r = button(i as i32);
                    if tool == 13 || tool == 14 {
                        let cx = (r.left + r.right) / 2;
                        let cy = (r.top + r.bottom) / 2;
                        let radius = if tool == 13 { px(9) } else { px(width + 1) };
                        pill(
                            back,
                            rect(cx - radius, cy - radius, 2 * radius, 2 * radius),
                            if tool == 13 { color } else { 0x383330 },
                        );
                        continue;
                    }
                    let active = mode == tool;
                    if active || tool == 5 {
                        pill(back, r, if active { 0xff7a00 } else { 0xe66b09 });
                    }
                    label(
                        back,
                        r,
                        caption,
                        if active || tool == 5 {
                            0xffffff
                        } else {
                            0x383330
                        },
                    );
                }
            }
            SelectObject(back, old_ui);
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
            } else {
                TOOLS
                    .iter()
                    .enumerate()
                    .find(|(i, _)| PtInRect(&button(*i as i32), pt) != 0)
                    .map(|(_, v)| v.0 as i32)
                    .unwrap_or(-1)
            };
            match button {
                0..=3 | 7..=12 => mode = button as usize,
                13 => {
                    let choice = menu(
                        win,
                        &[
                            (1, "红色"),
                            (2, "橙色"),
                            (3, "黄色"),
                            (4, "绿色"),
                            (5, "蓝色"),
                            (6, "紫色"),
                            (7, "黑色"),
                            (8, "白色"),
                        ],
                    );
                    if choice > 0 {
                        color = [
                            0x3030ed, 0x008aff, 0x00dfff, 0x42b32c, 0xff7500, 0xe34693, 0x151515,
                            0xffffff,
                        ][choice as usize - 1];
                    }
                }
                14 => {
                    let choice = menu(win, &[(2, "细   2 px"), (4, "中   4 px"), (8, "粗   8 px")]);
                    if choice > 0 {
                        width = choice;
                    }
                }
                4 => {
                    if let Some(old) = history.pop() {
                        layers = old;
                    }
                    start = None;
                    ReleaseCapture();
                }
                5 => break Some((render(base, &layers), layers)),
                6 => break None,
                _ if PtInRect(&viewport, pt) != 0 => {
                    let hit = layers
                        .iter()
                        .rposition(|l| PtInRect(&l.shape.bounds(), p) != 0);
                    if (mode == 3 || mode == 12) && hit.is_none() {
                        continue;
                    }
                    history.push(layers.clone());
                    if mode == 12 {
                        if let Some(i) = hit {
                            layers.remove(i);
                        }
                    } else if mode == 2 {
                        let i = hit
                            .filter(|i| matches!(layers[*i].shape, Shape::Text(..)))
                            .unwrap_or_else(|| {
                                layers.push(Layer {
                                    shape: Shape::Text(p.x, p.y, String::new()),
                                    color,
                                    width,
                                });
                                layers.len() - 1
                            });
                        if let Shape::Text(_, _, s) = &layers[i].shape {
                            SetWindowTextW(edit, wide(s).as_ptr());
                        }
                        SetWindowPos(
                            edit,
                            HWND_TOP,
                            pt.x.min(w - px(240)),
                            pt.y.min(h - px(36)),
                            px(230),
                            px(32),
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
                        layers.push(Layer {
                            shape: match mode {
                                0 => Shape::Box(r),
                                7 => Shape::Oval(r),
                                8 | 9 => Shape::Line(p, p, mode == 9),
                                10 => Shape::Pen(vec![p]),
                                11 => Shape::Mask(r),
                                _ => Shape::Block(r),
                            },
                            color,
                            width,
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
            let current = layers.last_mut().unwrap();
            if let Some(mut l) = layer.clone() {
                l.shape.shift(p.x - a.x, p.y - a.y);
                *current = l
            } else {
                match &mut current.shape {
                    Shape::Box(b) | Shape::Block(b) | Shape::Mask(b) | Shape::Oval(b) => *b = r,
                    Shape::Line(_, end, _) => *end = p,
                    Shape::Pen(v) => v.push(p),
                    _ => {}
                }
            }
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
    DeleteObject(ui);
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
            Layer {
                shape: Shape::Text(10, 10, "BetterShot".into()),
                color: 0x3030ed,
                width: 4,
            },
            Layer {
                shape: Shape::Box(rect(5, 5, 250, 75)),
                color: 0x3030ed,
                width: 4,
            },
        ],
    );
    assert_ne!(img.data, f.data);
    let result = recognize(&img);
    assert_eq!(result.unwrap(), "BetterShot");
    assert_ne!(open(&f, None, true, &[]).unwrap().0.data, f.data);
    assert!(open(&f, Some(&img), true, &[]).is_none());
}
#[test]
fn blur() {
    let mut f = sample();
    f.data[0] = 0;
    mosaic(&mut f, rect(0, 0, 2, 2));
    assert_eq!(f.data[0], 60);
    assert_eq!(f.data[8], 80);
}
