use super::*;
use windows_sys::Win32::Storage::FileSystem::{SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT};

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
// QuickLook 4.x's resident viewer reads one UTF-8 line per connection.
// Prepare the entire request before connecting. Never probe with an empty connection.
fn notify_viewer(path: &Path, closing: bool) -> bool {
    use std::io::Write;
    use windows_sys::Win32::Security::{Authorization::ConvertSidToStringSidW, *};
    let Some(path) = path.to_str() else {
        return false;
    };
    if path.contains(['|', '\r', '\n']) {
        return false;
    }
    let msg = if closing {
        "QuickLook.App.PipeMessages.Close||\r\n".to_owned()
    } else {
        format!("QuickLook.App.PipeMessages.Toggle|{path}|/top\r\n")
    };
    let sid = unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut data = [0usize; 64];
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            TokenUser,
            data.as_mut_ptr().cast(),
            std::mem::size_of_val(&data) as u32,
            &mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return false;
        }
        let mut text = null_mut();
        if ConvertSidToStringSidW((*data.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) == 0 {
            return false;
        }
        let sid = windows::core::PCWSTR(text).to_string();
        LocalFree(text.cast());
        let Ok(s) = sid else {
            return false;
        };
        s
    };
    let pipe = format!(r"\\.\pipe\QuickLook.App.Pipe.{sid}");
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    let Ok(mut f) = fs::OpenOptions::new()
        .write(true)
        .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
        .open(pipe)
    else {
        return false;
    };
    let mut pid = 0;
    unsafe {
        if windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId(
            f.as_raw_handle(),
            &mut pid,
        ) == 0
            || !quicklook_process(pid)
        {
            let _ = f.write_all(b"\r\n");
            return false;
        }
        AllowSetForegroundWindow(pid);
    }
    f.write_all(msg.as_bytes()).is_ok()
}

pub fn preview(path: &Path) -> bool {
    launch(path, true)
}
fn launch(path: &Path, resident: bool) -> bool {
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
        if (resident && notify_viewer(path, closing)) || cmd.spawn().is_ok() {
            if !closing {
                std::thread::spawn(move || unsafe {
                    for _ in 0..40 {
                        std::thread::sleep(std::time::Duration::from_millis(25));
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

#[test]
#[ignore = "requires QuickLook running on an interactive desktop"]
fn preview_latency() {
    let name = format!("BetterShot-test-{}.png", millis());
    let path = std::env::temp_dir().join(&name);
    sample().save(&path).unwrap();
    for direct in [false, true, true] {
        let start = Instant::now();
        assert!(launch(&path, direct));
        while unsafe { matching_preview(&name).is_null() } {
            assert!(start.elapsed().as_secs() < 6);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        eprintln!(
            "resident={direct} visible={}ms",
            start.elapsed().as_millis()
        );
        std::thread::sleep(std::time::Duration::from_millis(350));
        assert!(notify_viewer(&path, true));
        let close = Instant::now();
        while unsafe { !matching_preview(&name).is_null() } {
            assert!(close.elapsed().as_secs() < 4);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    fs::remove_file(path).unwrap();
}
