use super::*;
use windows::{
    Foundation::Numerics::Matrix3x2,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Gdi,
    },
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
    pub unsafe fn draw(
        &self,
        dc: HDC,
        r: RECT,
        dst: RECT,
        angle: f32,
    ) -> windows::core::Result<()> {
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
        let (s, c) = angle.sin_cos();
        let x = r.right as f32 / 2.;
        let y = r.bottom as f32 / 2.;
        t.SetTransform(&Matrix3x2 {
            M11: c,
            M12: s,
            M21: -s,
            M22: c,
            M31: x - c * x + s * y,
            M32: y - s * x - c * y,
        });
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
