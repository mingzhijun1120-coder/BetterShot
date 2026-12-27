use super::*;
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    Gdi,
};
pub struct Surface {
    target: ID2D1DCRenderTarget,
    image: ID2D1Bitmap,
}
impl Surface {
    pub unsafe fn new(frame: &Frame) -> windows::core::Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let pixel = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        };
        let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: pixel,
            dpiX: 96.,
            dpiY: 96.,
            ..Default::default()
        })?;
        let image = target.CreateBitmap(
            D2D_SIZE_U {
                width: frame.w as _,
                height: frame.h as _,
            },
            Some(frame.data.as_ptr().cast()),
            frame.w as u32 * 4,
            &D2D1_BITMAP_PROPERTIES {
                pixelFormat: pixel,
                dpiX: 96.,
                dpiY: 96.,
            },
        )?;
        Ok(Self { target, image })
    }
    pub unsafe fn draw(&self, dc: HDC, r: RECT, dst: RECT) -> windows::core::Result<()> {
        let t = &self.target;
        t.BindDC(
            Gdi::HDC(dc),
            &windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: r.right,
                bottom: r.bottom,
            },
        )?;
        t.BeginDraw();
        t.Clear(Some(&D2D1_COLOR_F {
            r: 0.995,
            g: 0.995,
            b: 0.998,
            a: 1.,
        }));
        t.DrawBitmap(
            &self.image,
            Some(&D2D_RECT_F {
                left: dst.left as _,
                top: dst.top as _,
                right: dst.right as _,
                bottom: dst.bottom as _,
            }),
            1.,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );
        t.EndDraw(None, None)
    }
}

// A transparent gutter lets the entire card rotate without clipping its corners.
// Physical guard band for controls and rotated corners through 200% DPI.
pub const PAD: i32 = 40;
#[derive(Default)]
pub struct Motion {
    entered: Option<Instant>,
    left: Option<Instant>,
    tail: (f32, f32),
    pub angle: f32,
    pub lift: f32,
}
impl Motion {
    pub fn stack(&mut self, angle: f32, now: Instant) -> bool {
        let changed = self.angle != angle || self.lift != 0.;
        *self = Self::default();
        self.angle = angle;
        // Seed the exit transition when opening the stack.
        self.left = Some(now);
        self.tail = (angle, 0.);
        changed
    }
    pub fn advance(&mut self, hover: bool, now: Instant) -> bool {
        let old = (self.angle, self.lift);
        if hover {
            if self.entered.is_none() {
                self.tail = old;
            }
            let start = *self.entered.get_or_insert(now);
            self.left = None;
            let t = now.duration_since(start).as_secs_f32();
            self.lift = self.tail.1 + (1. - self.tail.1) * timing::lift(t / 0.2);
            self.angle = -0.025 * (t * std::f32::consts::TAU / 0.8).sin()
                + self.tail.0 * (1. - timing::ease_out(t / 0.2));
        } else {
            if self.entered.take().is_some() {
                self.left = Some(now);
                self.tail = old;
            }
            if let Some(start) = self.left {
                let t = now.duration_since(start).as_secs_f32();
                self.angle = self.tail.0 * (1. - timing::ease_out(t / 0.22));
                self.lift = self.tail.1 * (1. - timing::lift(t / 0.16));
                if t >= 0.22 {
                    self.left = None;
                }
            }
        }
        old != (self.angle, self.lift)
    }
    pub fn local(&self, x: f32, y: f32, w: i32, h: i32) -> (f32, f32) {
        let (s, c) = self.angle.sin_cos();
        let cx = w as f32 / 2.;
        let cy = h as f32 / 2.;
        let k = 1. + 0.025 * self.lift;
        let dx = x - PAD as f32 - cx;
        let dy = y - PAD as f32 - cy;
        ((c * dx + s * dy) / k + cx, (-s * dx + c * dy) / k + cy)
    }
}

// Both DIBs are top-down BGRA. GDI does not preserve alpha, so compute coverage
// once after compositing the image, white frame, buttons and badge.
pub unsafe fn dib(dc: HDC, w: i32, h: i32) -> (HBITMAP, *mut u32) {
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut p = null_mut();
    let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut p, null_mut(), 0);
    (bmp, p.cast())
}
fn blend(a: u32, b: u32, t: u32) -> u32 {
    let mix = |a: u32, b: u32| (((a & 0xff00ff) * (256 - t) + (b & 0xff00ff) * t) >> 8) & 0xff00ff;
    mix(a, b) | (mix(a >> 8, b >> 8) << 8)
}
fn raster(src: &[u32], out: &mut [u32], w: i32, h: i32, m: &Motion, scale: f32, compact: bool) {
    let stride = (w + 2 * PAD) as usize;
    let (s, c) = m.angle.sin_cos();
    let k = 1. / (1. + 0.025 * m.lift);
    let (cx, cy) = (w as f32 / 2., h as f32 / 2.);
    let radius = ((if compact { 9. } else { 8. }) * scale).min(cx).min(cy);
    let still = m.lift == 0. && m.angle == 0.;
    for (y, row) in out.chunks_exact_mut(stride).enumerate() {
        let dy = y as f32 + 0.5 - PAD as f32 - cy;
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 + 0.5 - PAD as f32 - cx;
            let u = (c * dx + s * dy) * k;
            let v = (-s * dx + c * dy) * k;
            let qx = u.abs() - cx + radius;
            let qy = v.abs() - cy + radius;
            let dist = if qx > 0. && qy > 0. {
                (qx * qx + qy * qy).sqrt()
            } else {
                qx.max(qy)
            } - radius;
            let coverage = (0.5 - dist).clamp(0., 1.);
            // Approximate a 6pt blur with a smooth falloff, offset down by 2pt.
            let shadow = if coverage == 1. {
                0.
            } else {
                let sy = (v - 2. * scale).abs() - cy + radius;
                let d = if qx > 0. && sy > 0. {
                    (qx * qx + sy * sy).sqrt()
                } else {
                    qx.max(sy)
                } - radius;
                let u = (0.5 - d / (24. * scale)).clamp(0., 1.);
                0.18 * u * u * (3. - 2. * u)
            };
            if coverage == 0. {
                *p = ((255. * shadow) as u32) << 24;
                continue;
            }
            let sx = (u + cx - 0.5).clamp(0., (w - 1) as f32);
            let sy = (v + cy - 0.5).clamp(0., (h - 1) as f32);
            let i = sy as usize * w as usize + sx as usize;
            let col = if still {
                src[i]
            } else {
                let ix = usize::from((sx as i32) < w - 1);
                let iy = if (sy as i32) < h - 1 { w as usize } else { 0 };
                let tx = (sx.fract() * 256.) as u32;
                let ty = (sy.fract() * 256.) as u32;
                blend(
                    blend(src[i], src[i + ix], tx),
                    blend(src[i + iy], src[i + iy + ix], tx),
                    ty,
                )
            };
            let col = if !compact && dist > -scale - 0.5 {
                blend(
                    col,
                    0xffffff,
                    (141. * (scale + dist + 0.5).clamp(0., 1.)) as u32,
                )
            } else {
                col
            };
            *p = if coverage == 1. {
                col | 0xff000000
            } else {
                let a = ((coverage + (1. - coverage) * shadow) * 255.) as u32;
                (a << 24) | (blend(0, col, (coverage * 256.) as u32) & 0xffffff)
            };
        }
    }
}
pub struct Decor {
    pub compact: bool,
    pub close: bool,
    pub layers: i32,
    pub badge: Option<String>,
}

pub fn close_hit(x: i32, y: i32, scale: f32) -> bool {
    let axis = |p: i32| (-18. * scale..8. * scale).contains(&(p as f32));
    axis(x) && axis(y)
}

// Paint controls after clipping so they extend into the transparent gutter.
unsafe fn decorate(out: &mut [u32], stride: i32, w: i32, scale: f32, d: &Decor) {
    let scale = scale.min(PAD as f32 / 16.);
    let px = |n: f32| (n * scale).round() as i32;
    let (caption, color, right, top, height, font_size) = if let Some(text) = &d.badge {
        (
            text.as_str(),
            0x007aff,
            PAD + w + px(17. - 5. * d.layers as f32),
            PAD - px(21. - 5. * d.layers as f32),
            px(22.),
            px(12.),
        )
    } else if d.close {
        ("×", 0xff3b30, PAD + px(4.), PAD - px(14.), px(18.), px(16.))
    } else {
        return;
    };
    let dc = CreateCompatibleDC(null_mut());
    let font = CreateFontW(
        -font_size,
        0,
        0,
        0,
        700,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        w!("Segoe UI"),
    );
    let prev = SelectObject(dc, font);
    let mut text: SIZE = zeroed();
    GetTextExtentPoint32W(dc, wide(caption).as_ptr(), caption.len() as i32, &mut text);
    let width = if d.close {
        height
    } else {
        height.max(text.cx + px(8.)).min(right)
    };
    let (bitmap, bits) = dib(dc, width, height);
    if !bitmap.is_null() {
        let old = SelectObject(dc, bitmap);
        let r = rect(0, 0, width, height);
        fill(dc, r, 0);
        label(dc, r, caption, 0xffffff);
        GdiFlush();
        let mask = std::slice::from_raw_parts(bits, (width * height) as usize);
        let radius = height as f32 / 2.;
        for y in 0..height {
            let dy = y as f32 + 0.5 - radius;
            for x in 0..width {
                let dx = ((x as f32 + 0.5 - width as f32 / 2.).abs()
                    - (width - height) as f32 / 2.)
                    .max(0.);
                let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.);
                if coverage == 0. {
                    continue;
                }
                let color = blend(color, 0xffffff, mask[(y * width + x) as usize] & 255);
                let i = ((top + y) * stride + right - width + x) as usize;
                let prev = out[i];
                let a = coverage * 255. + (1. - coverage) * (prev >> 24) as f32;
                out[i] =
                    ((a as u32) << 24) | (blend(prev, color, (coverage * 256.) as u32) & 0xffffff);
            }
        }
        SelectObject(dc, old);
        DeleteObject(bitmap);
    }
    SelectObject(dc, prev);
    DeleteObject(font);
    DeleteDC(dc);
}

pub unsafe fn present(
    hwnd: HWND,
    src: &[u32],
    w: i32,
    h: i32,
    m: &Motion,
    alpha: u8,
    decor: Decor,
) -> bool {
    let size = SIZE {
        cx: w + 2 * PAD,
        cy: h + 2 * PAD,
    };
    let dc = CreateCompatibleDC(null_mut());
    let (bmp, bits) = dib(dc, size.cx, size.cy);
    if bmp.is_null() {
        DeleteDC(dc);
        return false;
    }
    let old = SelectObject(dc, bmp);
    let out = std::slice::from_raw_parts_mut(bits, (size.cx * size.cy) as usize);
    let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
    raster(src, out, w, h, m, scale, decor.compact);
    decorate(out, size.cx, w, scale, &decor);
    SetWindowLongPtrW(
        hwnd,
        GWLP_USERDATA,
        if decor.close {
            1
        } else if decor.badge.is_some() {
            2
        } else {
            0
        },
    );
    let op = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as _,
        BlendFlags: 0,
        SourceConstantAlpha: alpha,
        AlphaFormat: AC_SRC_ALPHA as _,
    };
    let ok = UpdateLayeredWindow(
        hwnd,
        null_mut(),
        std::ptr::null(),
        &size,
        dc,
        &POINT { x: 0, y: 0 },
        0,
        &op,
        ULW_ALPHA,
    );
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    ok != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hover_reentry_is_continuous() {
        let start = Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut m = Motion::default();
        m.advance(true, start);
        m.advance(true, at(200));
        m.advance(false, at(200));
        m.advance(false, at(240));
        let partial = (m.angle, m.lift);
        assert!(m.lift > 0. && m.lift < 1.);
        m.advance(true, at(240));
        assert_eq!(partial, (m.angle, m.lift));
        m.advance(true, at(440));
        assert_eq!(m.lift, 1.);
    }
    #[test]
    fn close_target_and_directional_shadow() {
        for scale in [1., 1.5, 2.] {
            assert!(close_hit((-5. * scale) as i32, (-5. * scale) as i32, scale));
            assert!(!close_hit((10. * scale) as i32, 0, scale));
            let (w, h) = (160, 100);
            let stride = w + 2 * PAD;
            let mut out = vec![0; (stride * (h + 2 * PAD)) as usize];
            raster(
                &vec![0x101010; (w * h) as usize],
                &mut out,
                w,
                h,
                &Motion::default(),
                scale,
                false,
            );
            let pixel = |x, y| out[((y + PAD) * stride + x + PAD) as usize];
            assert!(pixel(80, h + 4) >> 24 > pixel(80, -5) >> 24);
            assert!(pixel(0, 0) >> 24 < 64);
            assert_eq!(pixel(80, 12), 0xff101010);
            assert!(pixel(80, 0) & 255 > 16);
        }
    }
    #[test]
    fn border_and_content_sway_together_and_settle() {
        let t = Instant::now();
        let at = |ms| t + std::time::Duration::from_millis(ms);
        let mut m = Motion::default();
        m.advance(true, t);
        let (w, h) = (240, 120);
        let mut src = vec![0xffffff; w * h];
        for y in 4..h - 4 {
            src[y * w + 4..(y + 1) * w - 4].fill(0x0000ff);
        }
        let pitch = w + 2 * PAD as usize;
        let mut dst = vec![0; pitch * (h + 2 * PAD as usize)];
        for (ms, sign) in [(200, 1), (600, -1), (1000, 1)] {
            m.advance(true, at(ms));
            raster(&src, &mut dst, w as _, h as _, &m, 1., false);
            let edge = |x: usize, inside: bool| {
                (0..h)
                    .find(|y| {
                        let p = dst[y * pitch + x + PAD as usize];
                        p >> 24 > 220 && (!inside || p & 0xff00 == 0)
                    })
                    .unwrap() as i32
            };
            let a = edge(25, false) - edge(w - 25, false);
            let b = edge(25, true) - edge(w - 25, true);
            assert!(a * sign >= 3 && b * sign >= 3);
            assert!((a - b).abs() <= 1);
        }
        m.advance(false, at(1000));
        m.advance(false, at(1225));
        assert_eq!((m.angle, m.lift), (0., 0.));
    }
}
