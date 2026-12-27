use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};
#[path = "localsend_net.rs"]
mod net;
use net::{Event, Peer};

struct Dialog {
    path: PathBuf,
    peers: Vec<Peer>,
    selected: Option<usize>,
    offset: usize,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    id: String,
    port: u16,
    status: String,
    sending: bool,
    finished: bool,
    progress: (usize, usize),
    started: Instant,
}
fn px(n: i32, dpi: f32) -> i32 {
    (n as f32 * dpi).round() as i32
}
unsafe fn layout(h: HWND) -> (f32, i32, i32) {
    let d = GetDpiForWindow(h).max(96) as f32 / 96.;
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    (d, r.right, r.bottom)
}
unsafe fn paint(h: HWND, s: &Dialog) {
    let mut ps = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let (d, w, ht) = layout(h);
    let p = |n| px(n, d);
    fill(dc, rect(0, 0, w, ht), 0xf8f8f8);
    let font = CreateFontW(
        -p(15),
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
    let old = SelectObject(dc, font);
    label(
        dc,
        rect(p(20), p(12), w - p(40), p(32)),
        "发送截图 · LocalSend",
        0x202020,
    );
    label(
        dc,
        rect(p(20), p(48), w - p(40), p(25)),
        &s.status,
        0x555555,
    );
    let list = rect(p(16), p(80), w - p(32), p(210));
    popup::rounded(dc, list, p(12), 0xffffff, 0xe0e0e0);
    if s.peers.is_empty() {
        label(
            dc,
            rect(p(30), p(160), w - p(60), p(30)),
            "未发现设备 · 请确认位于同一局域网",
            0x777777,
        );
    }
    for (row, peer) in s.peers.iter().enumerate().skip(s.offset).take(5) {
        let y = p(84 + ((row - s.offset) as i32) * 40);
        if s.selected == Some(row) {
            popup::rounded(
                dc,
                rect(p(21), y, w - p(42), p(38)),
                p(8),
                0xf0e8de,
                0xe0d3c2,
            );
        }
        let security = if peer.https {
            "HTTPS"
        } else {
            "HTTP · 未加密"
        };
        label(
            dc,
            rect(p(32), y, w - p(64), p(38)),
            &format!("{}   ·   {}   ·   {}", peer.alias, peer.addr.ip(), security),
            0x222222,
        );
    }
    if s.progress.1 > 0 && s.sending {
        let width =
            ((w - p(40)) as f64 * (s.progress.0 as f64 / s.progress.1 as f64).clamp(0., 1.)) as i32;
        fill(dc, rect(p(20), p(302), w - p(40), p(4)), 0xe0e0e0);
        fill(dc, rect(p(20), p(302), width, p(4)), 0x3981dc);
    }
    let y = ht - p(48);
    popup::rounded(
        dc,
        rect(w - p(190), y, p(78), p(34)),
        p(10),
        0xffffff,
        0xd6d6d6,
    );
    label(
        dc,
        rect(w - p(176), y, p(62), p(34)),
        if s.sending { "取消" } else { "关闭" },
        0x222222,
    );
    let enabled = s.selected.is_some() && !s.sending && !s.finished;
    popup::rounded(
        dc,
        rect(w - p(104), y, p(84), p(34)),
        p(10),
        if enabled { 0xc57931 } else { 0xd8d8d8 },
        0xd0d0d0,
    );
    label(
        dc,
        rect(w - p(88), y, p(65), p(34)),
        "发送",
        if enabled { 0xffffff } else { 0x777777 },
    );
    SelectObject(dc, old);
    DeleteObject(font);
    EndPaint(h, &ps);
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Dialog;
    match m {
        WM_NCCREATE => {
            SetWindowLongPtrW(
                h,
                GWLP_USERDATA,
                (*(b as *const CREATESTRUCTW)).lpCreateParams as isize,
            );
            1
        }
        WM_NCDESTROY => {
            KillTimer(h, 9);
            if !ptr.is_null() {
                let s = Box::from_raw(ptr);
                s.stop.store(true, Ordering::Relaxed);
            }
            DefWindowProcW(h, m, a, b)
        }
        WM_PAINT => {
            if let Some(s) = ptr.as_ref() {
                paint(h, s);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            DestroyWindow(h);
            0
        }
        WM_KEYDOWN if a == 27 => {
            DestroyWindow(h);
            0
        }
        WM_TIMER => {
            if let Some(s) = ptr.as_mut() {
                let mut dirty = false;
                while let Ok(event) = s.rx.try_recv() {
                    dirty = true;
                    match event {
                        Event::Port(port) => s.port = port,
                        Event::Peer(p) => {
                            if let Some(old) = s
                                .peers
                                .iter_mut()
                                .find(|x| x.addr == p.addr && x.fingerprint == p.fingerprint)
                            {
                                *old = p;
                            } else {
                                s.peers.push(p);
                            }
                        }
                        Event::Status(t) => s.status = t,
                        Event::Progress(n, total) => {
                            s.progress = (n, total);
                            s.status = format!("发送中 · {}%", n * 100 / total.max(1));
                        }
                        Event::Done(result) => {
                            s.sending = false;
                            s.finished = true;
                            s.status = match result {
                                Ok(()) => "发送成功".into(),
                                Err(e) => {
                                    if s.stop.load(Ordering::Relaxed) {
                                        "已取消".into()
                                    } else {
                                        format!("发送失败：{e}")
                                    }
                                }
                            };
                        }
                    }
                }
                if !s.sending
                    && !s.finished
                    && s.peers.is_empty()
                    && s.started.elapsed().as_secs() >= 5
                    && s.status == "正在发现设备…"
                {
                    s.status = "未发现设备，仍在搜索…".into();
                    dirty = true;
                }
                if dirty {
                    InvalidateRect(h, std::ptr::null(), 0);
                }
            }
            0
        }
        WM_MOUSEWHEEL => {
            if let Some(s) = ptr.as_mut() {
                let delta = ((a >> 16) as i16) as i32;
                s.offset = if delta < 0 {
                    (s.offset + 1).min(s.peers.len().saturating_sub(5))
                } else {
                    s.offset.saturating_sub(1)
                };
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        WM_LBUTTONUP => {
            if let Some(s) = ptr.as_mut() {
                let (d, w, ht) = layout(h);
                let x = b as i16 as i32;
                let y = (b >> 16) as i16 as i32;
                let (x, y, ht) = (
                    (x as f32 / d) as i32,
                    (y as f32 / d) as i32,
                    (ht as f32 / d) as i32,
                );
                let w = (w as f32 / d) as i32;
                if (84..284).contains(&y) && !s.sending && !s.finished {
                    let i = s.offset + ((y - 84) / 40) as usize;
                    if i < s.peers.len() {
                        s.selected = Some(i);
                        s.status = format!("已选择 {}", s.peers[i].alias);
                    }
                } else if y >= ht - 52 {
                    if x >= w - 190 && x < w - 112 {
                        if s.sending {
                            s.stop.store(true, Ordering::Relaxed);
                            s.status = "正在取消…".into();
                        } else {
                            DestroyWindow(h);
                            return 0;
                        }
                    } else if x >= w - 104 && x < w - 20 && !s.sending && !s.finished {
                        if let Some(i) = s.selected {
                            s.sending = true;
                            s.status = "正在连接接收端…".into();
                            s.stop.store(false, Ordering::Relaxed);
                            net::send(
                                s.peers[i].clone(),
                                s.path.clone(),
                                s.id.clone(),
                                s.port,
                                s.stop.clone(),
                                s.tx.clone(),
                            );
                        }
                    }
                }
                InvalidateRect(h, std::ptr::null(), 0);
            }
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
pub fn show(path: &Path) {
    unsafe {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let id = uuid::Uuid::new_v4().to_string();
        let s = Box::into_raw(Box::new(Dialog {
            path: path.to_owned(),
            peers: Vec::new(),
            selected: None,
            offset: 0,
            stop: stop.clone(),
            tx: tx.clone(),
            rx,
            id: id.clone(),
            port: 0,
            status: "正在发现设备…".into(),
            sending: false,
            finished: false,
            progress: (0, 0),
            started: Instant::now(),
        }));
        let module = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = module;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = w!("BetterShot.Send");
        RegisterClassW(&wc);
        let at = cursor();
        let work = area(at);
        let d = GetDpiForSystem().max(96) as f32 / 96.;
        let (w, ht) = (px(460, d), px(360, d));
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            "BetterShot.Send"
                .encode_utf16()
                .chain([0])
                .collect::<Vec<_>>()
                .as_ptr(),
            w!("BetterShot · 发送"),
            WS_POPUP,
            (work.left + work.right - w) / 2,
            (work.top + work.bottom - ht) / 2,
            w,
            ht,
            null_mut(),
            null_mut(),
            module,
            s.cast(),
        );
        if h.is_null() {
            warn("无法打开设备选择窗口");
            return;
        }
        let radius = px(16, d);
        SetWindowRgn(
            h,
            CreateRoundRectRgn(0, 0, w + 1, ht + 1, radius, radius),
            0,
        );
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        SetFocus(h);
        SetTimer(h, 9, 80, None);
        net::discover(tx, stop, id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dialog_opens_without_sending_and_closes() {
        show(Path::new("synthetic.png"));
        unsafe {
            let h = FindWindowW(w!("BetterShot.Send"), null_mut());
            assert!(!h.is_null());
            assert_ne!(IsWindowVisible(h), 0);
            let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *const Dialog;
            assert!(!(*p).sending && (*p).selected.is_none());
            SendMessageW(h, WM_CLOSE, 0, 0);
            assert_eq!(IsWindow(h), 0);
        }
    }
}
