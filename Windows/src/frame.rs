use super::*;
#[derive(Clone)]
pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u8>,
}
impl Frame {
    pub fn info(&self) -> BITMAPINFO {
        let mut i: BITMAPINFO = unsafe { zeroed() };
        i.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as _;
        i.bmiHeader.biWidth = self.w;
        i.bmiHeader.biHeight = -self.h;
        i.bmiHeader.biPlanes = 1;
        i.bmiHeader.biBitCount = 32;
        i
    }
    pub unsafe fn grab(b: HBITMAP, r: RECT) -> Option<Self> {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 100000000 {
            return None;
        }
        let mut f = Self {
            w,
            h,
            data: vec![0; (w * h * 4) as usize],
        };
        let dc = GetDC(null_mut());
        let mem = CreateCompatibleDC(dc);
        let bmp = if b.is_null() {
            let x = CreateCompatibleBitmap(dc, w, h);
            let old = SelectObject(mem, x);
            let ok = BitBlt(mem, 0, 0, w, h, dc, r.left, r.top, SRCCOPY | CAPTUREBLT);
            SelectObject(mem, old);
            if ok == 0 {
                DeleteObject(x);
                null_mut()
            } else {
                x
            }
        } else {
            b
        };
        let mut info = f.info();
        let ok = GetDIBits(
            mem,
            bmp,
            0,
            h as _,
            f.data.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        if b.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(mem);
        ReleaseDC(null_mut(), dc);
        (ok == h).then_some(f)
    }
    pub fn crop(&self, r: RECT) -> Self {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut data = Vec::with_capacity((w * h * 4) as _);
        for y in r.top..r.bottom {
            let i = ((y * self.w + r.left) * 4) as usize;
            data.extend_from_slice(&self.data[i..i + w as usize * 4]);
        }
        Self { w, h, data }
    }
    pub unsafe fn draw(&self, dc: HDC, r: RECT) {
        SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, null_mut());
        StretchDIBits(
            dc,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            0,
            0,
            self.w,
            self.h,
            self.data.as_ptr().cast(),
            &self.info(),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
    pub fn save(&self, p: &Path) -> std::io::Result<()> {
        let file = fs::File::create_new(p)?;
        let mut enc = png::Encoder::new(&file, self.w as _, self.h as _);
        enc.set_color(png::ColorType::Rgba);
        enc.set_compression(png::Compression::Fast);
        let mut bytes = self.data.clone();
        for px in bytes.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        let mut out = enc.write_header()?;
        out.write_image_data(&bytes)?;
        out.finish()?;
        file.sync_all()
    }
    pub unsafe fn copy(&self, h: HWND) {
        let m = GlobalAlloc(GMEM_MOVEABLE, 40 + self.data.len());
        let p = GlobalLock(m) as *mut u8;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(
                (&self.info().bmiHeader as *const BITMAPINFOHEADER).cast::<u8>(),
                p,
                40,
            );
            std::ptr::copy_nonoverlapping(self.data.as_ptr(), p.add(40), self.data.len());
            GlobalUnlock(m);
            if OpenClipboard(h) != 0 {
                EmptyClipboard();
                let ok = SetClipboardData(8, m);
                CloseClipboard();
                if !ok.is_null() {
                    return;
                }
            }
        }
        GlobalFree(m);
    }
}
pub unsafe fn clipboard() -> Option<Frame> {
    let mut pid = 0;
    let owner = GetClipboardOwner();
    if owner.is_null() {
        return None;
    }
    GetWindowThreadProcessId(owner, &mut pid);
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = 1024;
    let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(proc);
    if ok == 0
        || !snipper(&String::from_utf16_lossy(&buf[..len as usize]))
        || OpenClipboard(null_mut()) == 0
    {
        return None;
    }
    if GetClipboardOwner() != owner {
        CloseClipboard();
        return None;
    }
    let b = GetClipboardData(2);
    let mut bm: BITMAP = zeroed();
    let f = if !b.is_null()
        && GetObjectW(b, size_of::<BITMAP>() as _, (&mut bm as *mut BITMAP).cast()) != 0
    {
        Frame::grab(b, rect(0, 0, bm.bmWidth, bm.bmHeight))
    } else {
        None
    };
    CloseClipboard();
    f
}
pub fn snipper(path: &str) -> bool {
    matches!(
        path.rsplit('\\')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "snippingtool.exe" | "screensketch.exe" | "screenclippinghost.exe"
    )
}
pub unsafe fn data_object(
    p: &Path,
) -> windows::core::Result<windows::Win32::System::Com::IDataObject> {
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
    let item: IShellItem =
        SHCreateItemFromParsingName(&windows::core::HSTRING::from(p.as_os_str()), None)?;
    item.BindToHandler(None, &BHID_DataObject)
}
pub unsafe fn drag(h: HWND, p: &Path) -> windows::core::Result<()> {
    use windows::Win32::{System::Ole::DROPEFFECT_COPY, UI::Shell::SHDoDragDrop};
    let obj = data_object(p)?;
    SHDoDragDrop(
        windows::Win32::Foundation::HWND(h),
        &obj,
        None,
        DROPEFFECT_COPY,
    )?;
    Ok(())
}
