use super::*;
pub const COLORS: [u32; 8] = [
    0x3030ed, 0x008aff, 0x00dfff, 0x42b32c, 0xff7500, 0xe34693, 0x151515, 0xffffff,
];
pub const WIDTHS: [i32; 3] = [2, 4, 8];
pub struct Bar {
    pub buttons: Vec<(i32, RECT)>,
    pub height: i32,
    dpi: f32,
}
impl Bar {
    pub fn new(w: i32, dpi: f32) -> Self {
        let two = w as f32 / dpi < 780.;
        let scale = if two { dpi.min(w as f32 / 414.) } else { dpi };
        let px = |n: i32| (n as f32 * scale).round() as i32;
        let mut buttons = vec![];
        let mut add = |id, x, y, width| {
            buttons.push((id, rect(px(x), px(y + 9), px(x + width) - px(x), px(30))))
        };
        for (i, id) in [0, 7, 8, 9, 10, 2, 1, 12, 16, 11, 3].iter().enumerate() {
            add(*id, 10 + i as i32 * 28, 0, 28);
        }
        for i in 0..3 {
            add(20 + i, 328 + i * 24, 0, 24);
        }
        let row = if two { 42 } else { 0 };
        let start = if two { 10 } else { 414 };
        for i in 0..8 {
            add(30 + i, start + i * 23, row, 23);
        }
        let right = (w as f32 / scale) as i32 - 10;
        for (id, x, width) in [(4, 164, 26), (15, 138, 26), (6, 104, 48), (5, 50, 50)] {
            add(id, right - x, row, width);
        }
        Self {
            buttons,
            height: px(48 + row),
            dpi: scale,
        }
    }
    pub unsafe fn hit(&self, p: POINT) -> i32 {
        self.buttons
            .iter()
            .find(|(_, r)| PtInRect(r, p) != 0)
            .map_or(-1, |b| b.0)
    }
    pub unsafe fn draw(
        &self,
        dc: HDC,
        mode: usize,
        width: i32,
        color: u32,
        enabled: [bool; 2],
        hover: i32,
    ) {
        let px = |v: i32| (v as f32 * self.dpi).round() as i32;
        for &(id, mut r) in &self.buttons {
            let cx = (r.left + r.right) / 2;
            let cy = (r.top + r.bottom) / 2;
            let dot = |rad: i32, c| pill(dc, rect(cx - rad, cy - rad, 2 * rad, 2 * rad), c);
            if (30..38).contains(&id) {
                let c = COLORS[(id - 30) as usize];
                if color == c || hover == id {
                    dot(px(11), if c == color { 0xe67a05 } else { 0xd7d7d7 });
                    dot(px(10), 0xffffff);
                }
                dot(px(9), 0xcacaca);
                dot((px(9) - 1).max(1), c);
                continue;
            }
            let selected =
                mode as i32 == id || (20..23).contains(&id) && WIDTHS[(id - 20) as usize] == width;
            let disabled = id == 4 && !enabled[0] || id == 15 && !enabled[1];
            let primary = id == 5;
            let bg = if primary {
                0xf57900
            } else if selected {
                0xffffff
            } else if hover == id && !disabled {
                0xe5e4e4
            } else {
                0xeeeeee
            };
            let ink = if disabled {
                0xbdbbb9
            } else if selected {
                0xdd6b02
            } else if primary {
                0xffffff
            } else {
                0x383635
            };
            InflateRect(&mut r, 0, -px(2));
            if selected || primary || hover == id || id == 6 {
                popup::rounded(dc, r, px(10), bg, if primary { bg } else { 0xd5d5d5 });
            } else if id != 4 && id != 15 {
                fill(dc, r, bg);
            }
            if (20..23).contains(&id) {
                dot(px(WIDTHS[(id - 20) as usize] / 2).max(2), ink);
                continue;
            }
            if id == 5 || id == 6 {
                label(dc, r, if primary { "完成" } else { "取消" }, ink);
                continue;
            }
            let pen = CreatePen(PS_SOLID, px(1).max(1), ink);
            let prev = SelectObject(dc, pen);
            let brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
            let line = |path: &[(i32, i32)]| {
                for (i, &(x, y)) in path.iter().enumerate() {
                    let (a, b) = (cx + px(x), cy + px(y));
                    if i == 0 {
                        MoveToEx(dc, a, b, null_mut());
                    } else {
                        LineTo(dc, a, b);
                    }
                }
            };
            let glyph = rect(cx - px(7), cy - px(5), px(14), px(10));
            match id {
                0 => {
                    Rectangle(dc, glyph.left, glyph.top, glyph.right + 1, glyph.bottom + 1);
                }
                7 => {
                    Ellipse(dc, cx - px(6), cy - px(6), cx + px(6) + 1, cy + px(6) + 1);
                }
                8 => line(&[(-6, 6), (6, -6)]),
                9 => {
                    line(&[(-6, 6), (6, -6), (-2, -6)]);
                    line(&[(6, -6), (6, 2)]);
                }
                10 => {
                    line(&[(-7, 7), (-6, 2), (3, -7), (7, -3), (-2, 6), (-7, 7)]);
                    line(&[(1, -5), (5, -1)]);
                }
                2 => {
                    line(&[(-6, -3), (-6, -6), (6, -6), (6, -3)]);
                    line(&[(0, -6), (0, 6)]);
                    line(&[(-3, 6), (4, 6)]);
                }
                1 => {
                    for j in 0..4 {
                        for i in 0..5 {
                            if (i + j) % 2 == 0 {
                                fill(
                                    dc,
                                    rect(cx + px(i * 3 - 7), cy + px(j * 3 - 6), px(3), px(3)),
                                    ink,
                                )
                            }
                        }
                    }
                }
                12 | 16 => {
                    line(&[(-7, 2), (2, -7), (7, -2), (-1, 6), (-4, 6), (-7, 2)]);
                    line(&[(-3, -2), (2, 3)]);
                    if id == 16 {
                        line(&[(-1, 6), (8, 6)]);
                        line(&[(1, -3), (4, 0)]);
                    }
                }
                11 => fill(dc, glyph, ink),
                3 => {
                    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        line(&[(0, 0), (7 * dx, 7 * dy), (4 * dx + dy * 3, 4 * dy + dx * 3)]);
                        line(&[(7 * dx, 7 * dy), (4 * dx - dy * 3, 4 * dy - dx * 3)]);
                    }
                }
                4 | 15 => {
                    let d = if id == 4 { 1 } else { -1 };
                    line(&[(-2 * d, -7), (-6 * d, -3), (-2 * d, 1)]);
                    line(&[
                        (-6 * d, -3),
                        (3 * d, -3),
                        (6 * d, 0),
                        (6 * d, 3),
                        (3 * d, 6),
                        (-2 * d, 6),
                    ]);
                }
                _ => {}
            }
            SelectObject(dc, brush);
            SelectObject(dc, prev);
            DeleteObject(pen);
        }
    }
}

#[test]
fn buttons_fit_and_do_not_overlap() {
    for (w, dpi) in [
        (788, 1.),
        (1000, 1.5),
        (1500, 2.),
        (560, 1.),
        (800, 1.),
        (1600, 2.),
    ] {
        let bar = Bar::new(w, dpi);
        for (i, (_, r)) in bar.buttons.iter().enumerate() {
            assert!(r.left >= 0 && r.right <= w && r.bottom <= bar.height);
            for (_, other) in &bar.buttons[..i] {
                assert!(
                    r.left >= other.right
                        || r.right <= other.left
                        || r.top >= other.bottom
                        || r.bottom <= other.top
                );
            }
        }
    }
}
