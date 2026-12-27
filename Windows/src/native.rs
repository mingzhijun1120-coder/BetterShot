use super::*;

// QuickLook can show a non-activating tool window. Match only the preview
// for this exact screenshot. Do not change focus if the user has already moved on.
unsafe fn matching_preview(name: &str) -> HWND {
    struct Match<'a> {
        name: &'a str,
        found: HWND,
    }
    unsafe extern "system" fn matches(h: HWND, data: isize) -> i32 {
        let query = &mut *(data as *mut Match);
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if IsWindowVisible(h) != 0 && pid != GetCurrentProcessId() {
            let mut title = [0u16; 512];
            let n = GetWindowTextW(h, title.as_mut_ptr(), 512);
            if String::from_utf16_lossy(&title[..n as usize]).contains(query.name)
                && quicklook_process(pid)
            {
                query.found = h;
                return 0;
            }
        }
        1
    }
    let mut q = Match {
        name,
        found: null_mut(),
    };
    EnumWindows(Some(matches), (&mut q as *mut Match) as isize);
    q.found
}
pub fn preview(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
        return false;
    };
    let closing = unsafe { !matching_preview(&name).is_null() };
    let initial = unsafe { GetForegroundWindow() } as usize;
    use std::os::windows::process::CommandExt;
    for (root, suffix) in [
        ("LOCALAPPDATA", "Programs/QuickLook/QuickLook.exe"),
        ("ProgramFiles", "QuickLook/QuickLook.exe"),
        ("LOCALAPPDATA", "Microsoft/WindowsApps/QuickLook.exe"),
    ] {
        let Some(dir) = std::env::var_os(root) else {
            continue;
        };
        let exe = PathBuf::from(dir).join(suffix);
        if !exe.is_file() {
            continue;
        }
        let mut cmd = std::process::Command::new(exe);
        cmd.arg(path).creation_flags(0x08000000);
        if !closing {
            cmd.arg("/top");
        }
        if cmd.spawn().is_ok() {
            if !closing {
                std::thread::spawn(move || unsafe {
                    for _ in 0..40 {
                        std::thread::sleep(std::time::Duration::from_millis(75));
                        if preview_foreground() || GetForegroundWindow() as usize != initial {
                            break;
                        }
                        let h = matching_preview(&name);
                        if !h.is_null() {
                            SetForegroundWindow(h);
                            break;
                        }
                    }
                });
            }
            return true;
        }
    }
    false
}

// Let QuickLook receive the second Space even if the mouse stays over the card.
pub unsafe fn preview_foreground() -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    quicklook_process(pid)
}
unsafe fn quicklook_process(pid: u32) -> bool {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return false;
    }
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let success = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n);
    CloseHandle(process);
    success != 0
        && String::from_utf16_lossy(&buf[..n as usize])
            .to_ascii_lowercase()
            .ends_with("\\quicklook.exe")
}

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
