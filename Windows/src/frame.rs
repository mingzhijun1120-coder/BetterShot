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
    pub fn load_cache(path: &Path) -> Option<Self> {
        let mut reader = png::Decoder::new(fs::File::open(path).ok()?)
            .read_info()
            .ok()?;
        let info = reader.info();
        if info.color_type != png::ColorType::Rgba
            || info.bit_depth != png::BitDepth::Eight
            || u64::from(info.width) * u64::from(info.height) > 100_000_000
        {
            return None;
        }
        let mut data = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut data).ok()?;
        for px in data.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        Some(Self {
            w: frame.width as i32,
            h: frame.height as i32,
            data,
        })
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
#[derive(Default)]
pub struct Recent(Option<(Instant, u64)>);
impl Recent {
    pub fn accept(&mut self, f: &Frame, now: Instant) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (f.w, f.h).hash(&mut h);
        f.data.hash(&mut h);
        let id = h.finish();
        if self
            .0
            .is_some_and(|(t, key)| id == key && now.duration_since(t).as_millis() < 2000)
        {
            return false;
        }
        self.0 = Some((now, id));
        true
    }
}
// Retry only the original notification. Never consume a later copy as a delayed screenshot.
pub struct ClipRequest {
    seq: u32,
    owner: HWND,
    pid: u32,
    started: Instant,
    pub point: POINT,
}
impl ClipRequest {
    pub fn valid(&self, seq: u32, owner: HWND, now: Instant) -> bool {
        seq == self.seq && owner == self.owner && now.duration_since(self.started).as_millis() < 400
    }
    pub unsafe fn new(seq: u32, point: POINT) -> Option<Self> {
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
        if ok == 0 || !snipper(&String::from_utf16_lossy(&buf[..len as usize])) {
            return None;
        }
        Some(Self {
            seq,
            owner,
            pid,
            started: Instant::now(),
            point,
        })
    }
    pub unsafe fn read(&self) -> Option<Frame> {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let mut pid = 0;
        let owner = GetClipboardOwner();
        GetWindowThreadProcessId(owner, &mut pid);
        if pid != self.pid || !self.valid(GetClipboardSequenceNumber(), owner, Instant::now()) {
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
fn drag_size(f: &Frame, dpi: u32) -> (i32, i32) {
    let k = (180. * dpi.max(96) as f32 / 96. / f.w.max(f.h) as f32).min(1.);
    (
        (f.w as f32 * k).round().max(1.) as i32,
        (f.h as f32 * k).round().max(1.) as i32,
    )
}
pub unsafe fn drag_image(
    h: HWND,
    f: &Frame,
    obj: &windows::Win32::System::Com::IDataObject,
) -> windows::core::Result<()> {
    use windows::Win32::{
        Foundation as wf,
        Graphics::Gdi as wg,
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Shell::{CLSID_DragDropHelper, IDragSourceHelper, SHDRAGIMAGE},
    };
    let helper: IDragSourceHelper =
        CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
    let (w, height) = drag_size(f, GetDpiForWindow(h));
    let dc = CreateCompatibleDC(null_mut());
    let (bmp, bits) = compositor::dib(dc, w, height);
    if bmp.is_null() {
        DeleteDC(dc);
        return Err(windows::core::Error::from_win32());
    }
    let old = SelectObject(dc, bmp);
    f.draw(dc, rect(0, 0, w, height));
    GdiFlush();
    for pixel in std::slice::from_raw_parts_mut(bits, (w * height) as usize) {
        *pixel |= 0xff000000;
    }
    SelectObject(dc, old);
    DeleteDC(dc);
    let image = SHDRAGIMAGE {
        sizeDragImage: wf::SIZE { cx: w, cy: height },
        ptOffset: wf::POINT {
            x: w / 2,
            y: height / 2,
        },
        hbmpDragImage: wg::HBITMAP(bmp),
        crColorKey: wf::COLORREF(0xffffffff),
    };
    // The helper owns the bitmap on success.
    let result = helper.InitializeFromBitmap(&image, obj);
    if result.is_err() {
        DeleteObject(bmp);
    }
    result
}
pub unsafe fn drag(h: HWND, p: &Path, f: &Frame) -> windows::core::Result<()> {
    use windows::Win32::{System::Ole::DROPEFFECT_COPY, UI::Shell::SHDoDragDrop};
    let obj = data_object(p)?;
    let _ = drag_image(h, f, &obj);
    SHDoDragDrop(
        windows::Win32::Foundation::HWND(h),
        &obj,
        None,
        DROPEFFECT_COPY,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_preview_keeps_aspect_ratio() {
        let mut f = sample();
        assert_eq!(drag_size(&f, 96), (180, 101));
        std::mem::swap(&mut f.w, &mut f.h);
        assert_eq!(drag_size(&f, 144), (152, 270));
    }
    #[test]
    fn clipboard_retries_are_scoped() {
        let t = Instant::now();
        let later = |ms| t + std::time::Duration::from_millis(ms);
        let r = ClipRequest {
            seq: 4,
            owner: null_mut(),
            pid: 1,
            started: t,
            point: POINT { x: 0, y: 0 },
        };
        assert!(r.valid(4, null_mut(), later(300)));
        assert!(!r.valid(5, null_mut(), later(1)));
        assert!(!r.valid(4, std::ptr::dangling_mut::<u8>().cast(), later(1)));
        assert!(!r.valid(4, null_mut(), later(400)));
        let mut recent = Recent::default();
        let mut f = sample();
        assert!(recent.accept(&f, t));
        assert!(!recent.accept(&f, later(80)));
        assert!(recent.accept(&f, later(2100)));
        f.data[2] ^= 1;
        assert!(recent.accept(&f, later(2200)));
    }
    #[test]
    fn shell_folder_accepts_png_copy() {
        use windows::Win32::{
            Foundation::POINTL,
            System::{
                Ole::{IDropTarget, DROPEFFECT_COPY},
                SystemServices::{MK_CONTROL, MK_LBUTTON},
            },
            UI::Shell::{BHID_SFUIObject, IShellItem, SHCreateItemFromParsingName},
        };
        unsafe {
            assert!(OleInitialize(null_mut()) >= 0);
            let root =
                std::env::temp_dir().join(format!("bs-drop-{}-{}", std::process::id(), millis()));
            fs::create_dir(&root).unwrap();
            let dest = root.join("接收目录");
            fs::create_dir(&dest).unwrap();
            let name = "测试 Shot.png";
            let file = root.join(name);
            sample().save(&file).unwrap();
            {
                let obj = data_object(&file).unwrap();
                drag_image(null_mut(), &sample(), &obj).unwrap();
                let item: IShellItem = SHCreateItemFromParsingName(
                    &windows::core::HSTRING::from(dest.as_os_str()),
                    None,
                )
                .unwrap();
                let target: IDropTarget = item.BindToHandler(None, &BHID_SFUIObject).unwrap();
                let mut effect = DROPEFFECT_COPY;
                target
                    .DragEnter(
                        &obj,
                        MK_CONTROL | MK_LBUTTON,
                        POINTL::default(),
                        &mut effect,
                    )
                    .unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                target
                    .Drop(&obj, MK_CONTROL, POINTL::default(), &mut effect)
                    .unwrap();
                assert_eq!(effect, DROPEFFECT_COPY);
                assert_eq!(fs::read(&file).unwrap(), fs::read(dest.join(name)).unwrap());
            }
            OleUninitialize();
            fs::remove_dir_all(root).unwrap();
        }
    }
}
