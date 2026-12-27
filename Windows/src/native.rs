use super::*;

pub use super::preview::{preview, preview_foreground};

#[derive(Default)]
pub struct Space {
    armed: bool,
    resume: Option<Instant>,
}
impl Space {
    pub unsafe fn update(&mut self, owner: HWND, hover: HWND) {
        let want = !hover.is_null()
            && self.resume.is_none_or(|t| Instant::now() >= t)
            && !preview_foreground();
        if want && !self.armed {
            self.armed = RegisterHotKey(owner, 2, MOD_NOREPEAT, VK_SPACE as u32) != 0;
        } else if !want && self.armed {
            UnregisterHotKey(owner, 2);
            self.armed = false;
        }
    }
    pub unsafe fn suspend(&mut self, owner: HWND) {
        self.update(owner, null_mut());
        self.resume = Some(Instant::now() + std::time::Duration::from_millis(150));
    }
}

// Render the existing resource without the large transparent macOS app-icon margins.
pub unsafe fn tray_icon(module: HINSTANCE, owner: HWND) -> HICON {
    let source = LoadImageW(module, 1 as _, IMAGE_ICON, 64, 64, LR_SHARED);
    if source.is_null() {
        return LoadIconW(module, 1 as _);
    }
    let dc = CreateCompatibleDC(null_mut());
    let (bmp, bits) = compositor::dib(dc, 64, 64);
    if bmp.is_null() {
        DeleteDC(dc);
        return source;
    }
    let old = SelectObject(dc, bmp);
    std::ptr::write_bytes(bits, 0, 4096);
    DrawIconEx(dc, 0, 0, source, 64, 64, 0, null_mut(), DI_NORMAL);
    GdiFlush();
    let pixels = std::slice::from_raw_parts(bits, 4096);
    let margin = (0..30)
        .find(|&i| {
            (0..64).any(|j| pixels[i * 64 + j] >> 24 >= 96 || pixels[j * 64 + i] >> 24 >= 96)
        })
        .unwrap_or(0);
    let n = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(owner).max(96)).max(16);
    let (color, out) = compositor::dib(dc, n, n);
    let mask = CreateBitmap(n, n, 1, 1, null_mut());
    let mut icon = null_mut();
    if !color.is_null() && !mask.is_null() {
        let side = 64 - 2 * margin;
        for y in 0..n as usize {
            for x in 0..n as usize {
                let sample = |i: usize, j: usize| {
                    margin + ((i * 8 + j) * side / (8 * n as usize)).min(side - 1)
                };
                let mut sum = [0u32; 4];
                for dy in 0..8 {
                    for dx in 0..8 {
                        let p = pixels[sample(y, dy) * 64 + sample(x, dx)];
                        for (s, b) in sum.iter_mut().zip(p.to_le_bytes()) {
                            *s += b as u32;
                        }
                    }
                }
                *out.add(y * n as usize + x) =
                    u32::from_le_bytes(sum.map(|s| ((s + 32) / 64) as u8));
            }
        }
        icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        });
        if std::env::args().any(|x| x == "--self-test") {
            eprintln!("tray ink bounds {} of 64, target {n}", side);
        }
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteObject(color);
    DeleteObject(mask);
    DeleteDC(dc);
    if icon.is_null() {
        source
    } else {
        icon
    }
}
