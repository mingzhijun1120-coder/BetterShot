use super::*;

pub unsafe fn rounded(dc: HDC, r: RECT, d: i32, bg: u32, edge: u32) {
    let pen = CreatePen(PS_SOLID, 1, edge);
    let brush = CreateSolidBrush(bg);
    let p = SelectObject(dc, pen);
    let b = SelectObject(dc, brush);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, d, d);
    SelectObject(dc, b);
    SelectObject(dc, p);
    DeleteObject(pen);
    DeleteObject(brush);
}

pub unsafe fn menu(owner: HWND, items: &[(usize, &str)]) -> i32 {
    let at = cursor();
    let work = area(at);
    let h = window(0);
    if h.is_null() {
        return 0;
    }
    SetWindowPos(h, HWND_TOPMOST, at.x, at.y, 1, 1, SWP_NOACTIVATE);
    let dpi = GetDpiForWindow(h).max(96) as f32 / 96.;
    let px = |n: i32| (n as f32 * dpi).round() as i32;
    let font = CreateFontW(
        -px(12),
        0,
        0,
        0,
        400,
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
    let dc = GetDC(h);
    let mem = CreateCompatibleDC(dc);
    let prev = SelectObject(mem, font);
    let mut width = px(172);
    let mut top = px(4);
    let rows: Vec<_> = items
        .iter()
        .map(|&(id, text)| {
            let checked = text.starts_with('✓');
            let title = wide(text.trim_start_matches('✓').trim_start());
            let mut size = zeroed::<SIZE>();
            GetTextExtentPoint32W(mem, title.as_ptr(), title.len() as i32 - 1, &mut size);
            width = width.max(
                size.cx
                    + px(if id == 2 && text.starts_with("更改") {
                        64
                    } else {
                        51
                    }),
            );
            let height = px(if id == 0 { 8 } else { 23 });
            let y = top;
            top += height;
            (id, title, checked, y, height)
        })
        .collect();
    let height = top + px(4);
    let x = if at.x + width > work.right {
        at.x - width
    } else {
        at.x
    }
    .max(work.left);
    let y = if at.y + height > work.bottom {
        at.y - height
    } else {
        at.y
    }
    .max(work.top);
    let bmp = CreateCompatibleBitmap(dc, width, height);
    let old = SelectObject(mem, bmp);
    let radius = px(10);
    SetWindowRgn(
        h,
        CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius),
        0,
    );
    SetWindowPos(h, HWND_TOPMOST, x, y, width, height, SWP_SHOWWINDOW);
    SetForegroundWindow(h);
    SetFocus(h);
    SetCapture(h);
    SetTimer(h, 3, 80, None);
    let mut selected = None;
    let mut dirty = true;
    let mut m: MSG = zeroed();
    if std::env::args().any(|a| a == "--self-test") {
        PostMessageW(h, WM_KEYDOWN, 27, 0);
    }
    let result = loop {
        if dirty {
            fill(mem, rect(0, 0, width, height), 0xf8f8f8);
            rounded(mem, rect(0, 0, width, height), radius, 0xf8f8f8, 0xdadada);
            SetBkMode(mem, TRANSPARENT as _);
            for (i, (id, title, checked, y, ht)) in rows.iter().enumerate() {
                if *id == 0 {
                    fill(mem, rect(px(9), y + ht / 2, width - px(18), 1), 0xd7d7d7);
                    continue;
                }
                if selected == Some(i) {
                    rounded(
                        mem,
                        rect(px(4), *y, width - px(8), *ht),
                        px(7),
                        0xeaeaea,
                        0xeaeaea,
                    );
                }
                let color = if *id == 15 { 0x2929c3 } else { 0x171717 };
                let mut line = rect(px(36), *y, width - px(44), *ht);
                SetTextColor(mem, color);
                DrawTextW(
                    mem,
                    title.as_ptr(),
                    -1,
                    &mut line,
                    DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                );
                if *checked {
                    let cy = y + ht / 2;
                    let pen = CreatePen(PS_SOLID, px(1), color);
                    let old = SelectObject(mem, pen);
                    MoveToEx(mem, px(13), cy, null_mut());
                    LineTo(mem, px(16), cy + px(3));
                    LineTo(mem, px(22), cy - px(3));
                    SelectObject(mem, old);
                    DeleteObject(pen);
                }
                if *id == 2 && items[i].1.starts_with("更改") {
                    label(mem, rect(width - px(23), *y, px(14), *ht), "›", color);
                }
            }
            BitBlt(dc, 0, 0, width, height, mem, 0, 0, SRCCOPY);
            dirty = false;
        }
        if GetMessageW(&mut m, h, 0, 0) <= 0 || GetCapture() != h {
            break 0;
        }
        match m.message {
            WM_KEYDOWN => match m.wParam {
                27 => break 0,
                13 | 32 => {
                    if let Some(i) = selected {
                        break items[i].0 as i32;
                    }
                }
                38 | 40 => {
                    let n = items.len();
                    let step = if m.wParam == 38 { n - 1 } else { 1 };
                    let mut i = selected.unwrap_or(if m.wParam == 38 { 0 } else { n - 1 });
                    for _ in 0..n {
                        i = (i + step) % n;
                        if items[i].0 != 0 {
                            break;
                        }
                    }
                    selected = Some(i);
                    dirty = true;
                }
                _ => {}
            },
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
                let p = POINT {
                    x: m.lParam as i16 as i32,
                    y: (m.lParam >> 16) as i16 as i32,
                };
                let inside = PtInRect(&rect(0, 0, width, height), p) != 0;
                let hit = rows
                    .iter()
                    .position(|(id, _, _, y, ht)| inside && *id != 0 && p.y >= *y && p.y < y + ht);
                if hit != selected {
                    selected = hit;
                    dirty = true;
                }
                if !inside && m.message != WM_MOUSEMOVE {
                    break 0;
                }
                if matches!(m.message, WM_LBUTTONUP | WM_RBUTTONUP) {
                    if let Some(i) = hit {
                        break items[i].0 as i32;
                    }
                }
            }
            PAINT => dirty = true,
            WM_TIMER if GetForegroundWindow() != h => break 0,
            _ if m.message == WM_CLOSE + 100 => break 0,
            _ => {
                DispatchMessageW(&m);
            }
        }
    };
    if GetCapture() == h {
        ReleaseCapture();
    }
    SelectObject(mem, old);
    SelectObject(mem, prev);
    DeleteObject(bmp);
    DeleteObject(font);
    DeleteDC(mem);
    ReleaseDC(h, dc);
    DestroyWindow(h);
    if IsWindowVisible(owner) != 0 {
        SetForegroundWindow(owner);
    }
    result
}
