use super::*;

#[derive(Clone, Copy, Default)]
struct Pane {
    zoom: f32,
    x: f32,
    y: f32,
}
impl Pane {
    fn fit(f: &Frame, r: RECT) -> f32 {
        ((r.right - r.left) as f32 / f.w as f32)
            .min((r.bottom - r.top) as f32 / f.h as f32)
            .clamp(0.02, 1.)
    }
    fn target(&mut self, f: &Frame, r: RECT) -> RECT {
        let k = Self::fit(f, r);
        self.zoom = self.zoom.clamp(1., 8. / k);
        let w = (f.w as f32 * k * self.zoom).round().max(1.) as i32;
        let h = (f.h as f32 * k * self.zoom).round().max(1.) as i32;
        let dx = (w - r.right + r.left).max(0) as f32 / 2.;
        let dy = (h - r.bottom + r.top).max(0) as f32 / 2.;
        self.x = self.x.clamp(-dx, dx);
        self.y = self.y.clamp(-dy, dy);
        rect(
            (r.left + r.right - w) / 2 + self.x.round() as i32,
            (r.top + r.bottom - h) / 2 + self.y.round() as i32,
            w,
            h,
        )
    }
    fn scale(&mut self, factor: f32, limit: f32) {
        let old = self.zoom.max(1.);
        self.zoom = (old * factor).clamp(1., limit);
        self.x *= self.zoom / old;
        self.y *= self.zoom / old;
    }
}

fn sync_zoom(panes: &mut [Pane; 2], pair: [&Frame; 2], view: RECT) {
    let limit = 8. / Pane::fit(pair[0], view).max(Pane::fit(pair[1], view));
    let zoom = panes[0].zoom.clamp(1., limit);
    for pane in panes {
        pane.scale(zoom / pane.zoom.max(1.), limit);
    }
}

#[test]
fn switching_comparison_preserves_linked_zoom() {
    let f = sample();
    let mut panes = [Pane::default(); 2];
    panes[0].scale(1.25, 8.);
    sync_zoom(&mut panes, [&f, &f], rect(0, 0, 320, 180));
    assert_eq!(panes[1].zoom, 1.25);
}

unsafe fn draw_clipped(dc: HDC, image: &Frame, clip: RECT, dst: RECT) {
    let saved = SaveDC(dc);
    IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    image.draw(dc, dst);
    RestoreDC(dc, saved);
}

// The clicked image stays on the left; the thumbnail strip selects the right pane.
pub unsafe fn show(images: &[&Frame], test: bool) {
    if images.len() < 2 {
        return;
    }
    let a = area(cursor());
    let dpi = GetDpiForSystem().max(96) as f32 / 96.;
    let width = (900. * dpi) as i32;
    let height = (570. * dpi) as i32;
    let w = width.min(a.right - a.left - 24);
    let h = height.min(a.bottom - a.top - 24);
    let win = CreateWindowExW(
        WS_EX_TOPMOST,
        w!("BetterShot.Native"),
        w!("BetterShot · 截图对照"),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        (a.left + a.right - w) / 2,
        (a.top + a.bottom - h) / 2,
        w,
        h,
        null_mut(),
        null_mut(),
        GetModuleHandleW(std::ptr::null()),
        null_mut(),
    );
    if win.is_null() {
        return;
    }
    ShowWindow(win, SW_SHOW);
    SetForegroundWindow(win);
    SetFocus(win);
    let mut panes = [Pane::default(); 2];
    let mut selected = 0usize;
    let mut together = true;
    let mut right = 1usize;
    let mut first = 1usize;
    let mut drag: Option<POINT> = None;
    let mut m: MSG = zeroed();
    let mut dirty = true;
    if test {
        for key in [187, 84, 9, 189, 48, 27] {
            PostMessageW(win, WM_KEYDOWN, key, 0);
        }
    }
    loop {
        let mut r = zeroed();
        GetClientRect(win, &mut r);
        let (w, h) = (r.right, r.bottom);
        let dpi = GetDpiForWindow(win).max(96) as f32 / 96.;
        let px = |n: i32| (n as f32 * dpi).round() as i32;
        let top = px(50);
        let foot = if images.len() > 2 { px(90) } else { px(32) };
        let gutter = px(6);
        let width = (w / 2 - 2 * gutter).max(1);
        let viewport = |i: usize| {
            rect(
                gutter + i as i32 * (w / 2),
                top,
                width,
                (h - top - foot).max(1),
            )
        };
        let size = ((w - px(12)) / 5).clamp(1, px(105));
        let btn = |i: i32| rect(gutter + size * i, px(8), (size - px(4)).max(1), px(32));
        let tile = px(78);
        let slots = ((w - 2 * gutter) / tile).max(1) as usize;
        first = first.min(images.len().saturating_sub(slots).max(1));
        let thumb = |j: usize| {
            rect(
                gutter + (j - first) as i32 * tile,
                h - px(55),
                tile - gutter,
                px(48),
            )
        };
        let end = images.len().min(first + slots);
        let pair = [images[0], images[right]];
        if dirty && w > 0 && h > 0 {
            if together {
                sync_zoom(&mut panes, pair, viewport(0));
            }
            let dc = GetDC(win);
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(mem, bmp);
            let font = CreateFontW(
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
            let prev = SelectObject(mem, font);
            fill(mem, r, 0xf8f7f6);
            fill(mem, rect(0, 0, w, top - gutter), 0xffffff);
            for (i, s) in [
                if together {
                    "✓ 同时调整"
                } else {
                    "独立调整"
                },
                "＋ 放大",
                "－ 缩小",
                "复位",
                "完成",
            ]
            .iter()
            .enumerate()
            {
                let b = btn(i as i32);
                let on = i == 0 && together;
                pill(mem, b, if on { 0xff7900 } else { 0xf6f2ee });
                label(mem, b, s, if on { 0xffffff } else { 0x38332c });
            }
            for i in 0..2 {
                let v = viewport(i);
                fill(mem, v, 0xeceae8);
                let d = panes[i].target(pair[i], v);
                draw_clipped(mem, pair[i], v, d);
                if !together && selected == i {
                    let mut border = v;
                    let b = CreateSolidBrush(0xff7900);
                    for _ in 0..px(2) {
                        FrameRect(mem, &border, b);
                        InflateRect(&mut border, -1, -1);
                    }
                    DeleteObject(b);
                }
                label(
                    mem,
                    rect(v.left, v.bottom, width, px(32)),
                    &format!(
                        "{} × {}      {:.0}%",
                        pair[i].w,
                        pair[i].h,
                        panes[i].zoom * 100.
                    ),
                    0x605550,
                );
            }
            if images.len() > 2 {
                for (j, img) in images.iter().enumerate().take(end).skip(first) {
                    let mut b = thumb(j);
                    fill(mem, b, if j == right { 0xff7900 } else { 0xe2dfdc });
                    InflateRect(&mut b, -px(3), -px(3));
                    let d = Pane::default().target(img, b);
                    draw_clipped(mem, img, b, d);
                }
            }
            BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, prev);
            DeleteObject(font);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(win, dc);
            dirty = false;
        }
        if GetMessageW(&mut m, win, 0, 0) <= 0 || m.message == WM_CLOSE + 100 {
            break;
        }
        let mut p = m.pt;
        ScreenToClient(win, &mut p);
        let mut command = None;
        match m.message {
            PAINT | WM_SIZE => dirty = true,
            WM_KEYDOWN => match m.wParam {
                27 => break,
                84 => command = Some(0),
                187 | 107 => command = Some(1),
                189 | 109 => command = Some(2),
                48 | 96 => command = Some(3),
                9 => {
                    selected = 1 - selected;
                    dirty = true
                }
                37 | 39 => {
                    right = if m.wParam == 37 {
                        if right == 1 {
                            images.len() - 1
                        } else {
                            right - 1
                        }
                    } else {
                        right % (images.len() - 1) + 1
                    };
                    if right < first || right >= end {
                        first = right
                    }
                    panes[1] = if together { panes[0] } else { Pane::default() };
                    dirty = true;
                }
                _ => {}
            },
            WM_LBUTTONDOWN => {
                if p.y < top {
                    command = (0..5).find(|i| PtInRect(&btn(*i), p) != 0);
                } else if p.y >= h - px(55) && images.len() > 2 {
                    if let Some(j) = (first..end).find(|j| PtInRect(&thumb(*j), p) != 0) {
                        right = j;
                        panes[1] = if together { panes[0] } else { Pane::default() };
                        selected = 1;
                        dirty = true;
                    }
                } else if let Some(i) = (0..2).find(|i| PtInRect(&viewport(*i), p) != 0) {
                    selected = i;
                    drag = Some(p);
                    SetCapture(win);
                    dirty = true;
                }
            }
            WM_MOUSEWHEEL => {
                let up = (m.wParam >> 16) as i16 > 0;
                if images.len() > 2 && p.y >= h - px(55) {
                    first = if up {
                        first.saturating_sub(1).max(1)
                    } else {
                        first + 1
                    };
                    dirty = true;
                } else {
                    selected = usize::from(p.x >= w / 2);
                    command = Some(if up { 1 } else { 2 });
                }
            }
            WM_MOUSEMOVE => {
                if let Some(last) = drag {
                    if GetCapture() != win {
                        drag = None;
                        continue;
                    }
                    for (i, pane) in panes.iter_mut().enumerate() {
                        if together || selected == i {
                            pane.x += (p.x - last.x) as f32;
                            pane.y += (p.y - last.y) as f32;
                        }
                    }
                    drag = Some(p);
                    dirty = true;
                }
            }
            WM_LBUTTONUP => {
                drag = None;
                ReleaseCapture();
            }
            _ => {
                DispatchMessageW(&m);
            }
        }
        if let Some(action) = command {
            if action == 4 {
                break;
            }
            if action == 0 {
                together = !together;
                if together {
                    panes[1 - selected] = panes[selected];
                }
            } else {
                for (i, pane) in panes.iter_mut().enumerate() {
                    if together || i == selected {
                        if action == 3 {
                            *pane = Pane::default()
                        } else {
                            pane.scale(
                                if action == 1 { 1.25 } else { 0.8 },
                                8. / Pane::fit(pair[i], viewport(i)),
                            )
                        }
                    }
                }
            }
            dirty = true;
        }
    }
    if GetCapture() == win {
        ReleaseCapture();
    }
    DestroyWindow(win);
}

#[test]
fn zoom_pan_and_reset() {
    let f = sample();
    let mut p = Pane::default();
    let v = rect(0, 0, 160, 90);
    assert_eq!(p.target(&f, v).right, 160);
    p.scale(1.25, 16.);
    p.x = 200.;
    assert_eq!(p.target(&f, v).left, 0);
    assert_eq!(p.x, 20.);
    p.scale(0.8, 16.);
    assert_eq!(p.target(&f, v).right, 160);
    assert_eq!(p.x, 0.);
}
