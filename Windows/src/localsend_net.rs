use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc,
    },
    time::Duration,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub alias: String,
    pub addr: SocketAddr,
    pub https: bool,
    pub fingerprint: String,
}
pub enum Event {
    Peer(Peer),
    Port(u16),
    Status(String),
    Progress(usize, usize),
    Done(Result<(), String>),
}
fn fingerprint(s: &str) -> String {
    s.chars()
        .filter(|c| *c != ':')
        .flat_map(char::to_lowercase)
        .collect()
}
fn peer(v: &Value, ip: IpAddr) -> Option<Peer> {
    let port = u16::try_from(v["port"].as_u64()?)
        .ok()
        .filter(|p| *p != 0)?;
    let https = match v["protocol"].as_str()? {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let fp = fingerprint(v["fingerprint"].as_str()?);
    if fp.is_empty() || (https && (fp.len() != 64 || !fp.bytes().all(|c| c.is_ascii_hexdigit()))) {
        return None;
    }
    Some(Peer {
        alias: v["alias"].as_str()?.chars().take(60).collect(),
        addr: SocketAddr::new(ip, port),
        https,
        fingerprint: fp,
    })
}
fn info(port: u16, id: &str) -> Value {
    json!({"alias":"BetterShot","version":"2.0","deviceModel":"Windows","deviceType":"desktop","fingerprint":id,"port":port,"protocol":"http","download":false})
}
fn request_bytes(
    stream: &mut impl Write,
    method: &str,
    path: &str,
    host: SocketAddr,
    body: &[u8],
) -> std::io::Result<()> {
    let content_type = if path.contains("prepare-upload") {
        "application/json"
    } else {
        "application/octet-stream"
    };
    write!(stream,"{method} {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len())?;
    stream.write_all(body)
}
// Read bounded headers and content-length bodies. LocalSend responses are small JSON.
fn response(stream: &mut impl Read) -> Result<(u16, Vec<u8>), String> {
    let mut header = Vec::new();
    let mut byte = [0];
    while !header.ends_with(b"\r\n\r\n") {
        if header.len() >= 16384 {
            return Err("响应头过大".into());
        }
        stream.read_exact(&mut byte).map_err(|e| e.to_string())?;
        header.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&header);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or("无效响应")?;
    let len = head.lines().find_map(|l| {
        l.split_once(':')
            .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, v)| v.trim().parse::<usize>().ok())
    });
    if len.is_some_and(|n| n > 1024 * 1024) {
        return Err("响应过大".into());
    }
    let mut body = Vec::new();
    if head.lines().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
        })
    }) {
        loop {
            let mut line = Vec::new();
            let mut b = [0];
            while !line.ends_with(b"\r\n") {
                if line.len() > 128 {
                    return Err("无效的分块响应".into());
                }
                stream.read_exact(&mut b).map_err(|e| e.to_string())?;
                line.push(b[0]);
            }
            let n = usize::from_str_radix(
                String::from_utf8_lossy(&line)
                    .trim()
                    .split(';')
                    .next()
                    .unwrap_or(""),
                16,
            )
            .map_err(|_| "无效的分块长度")?;
            if n == 0 {
                break;
            }
            if n > 1024 * 1024 - body.len() {
                return Err("响应过大".into());
            }
            let at = body.len();
            body.resize(at + n, 0);
            stream
                .read_exact(&mut body[at..])
                .map_err(|e| e.to_string())?;
            let mut crlf = [0; 2];
            stream.read_exact(&mut crlf).map_err(|e| e.to_string())?;
            if crlf != *b"\r\n" {
                return Err("无效的分块响应".into());
            }
        }
    } else if let Some(n) = len {
        body.resize(n, 0);
        stream.read_exact(&mut body).map_err(|e| e.to_string())?;
    } else if status != 204 {
        stream
            .take(1024 * 1024 + 1)
            .read_to_end(&mut body)
            .map_err(|e| e.to_string())?;
    }
    Ok((status, body))
}
fn register(mut s: TcpStream, info: &Value) -> std::io::Result<Option<Value>> {
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    s.set_write_timeout(Some(Duration::from_millis(500)))?;
    let mut head = Vec::new();
    let mut b = [0];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 8192 {
        s.read_exact(&mut b)?;
        head.push(b[0]);
    }
    let h = String::from_utf8_lossy(&head);
    if !h.starts_with("POST /api/localsend/v2/register ") {
        return Ok(None);
    }
    let n = h
        .lines()
        .find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    if n > 8192 {
        return Ok(None);
    }
    let mut body = vec![0; n];
    s.read_exact(&mut body)?;
    let out = info.to_string();
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",out.len(),out)?;
    Ok(serde_json::from_slice(&body).ok())
}
pub fn discover(tx: Sender<Event>, stop: Arc<AtomicBool>, id: String) {
    std::thread::spawn(move || {
        use socket2::{Domain, Protocol, Socket, Type};
        let listener = match TcpListener::bind("0.0.0.0:0") {
            Ok(l) => l,
            Err(e) => {
                let _ = tx.send(Event::Status(format!("无法启动发现服务：{e}")));
                return;
            }
        };
        let _ = listener.set_nonblocking(true);
        let port = listener.local_addr().unwrap().port();
        let _ = tx.send(Event::Port(port));
        let info = info(port, &id);
        let sock = (|| -> std::io::Result<UdpSocket> {
            let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
            s.set_reuse_address(true)?;
            s.bind(&"0.0.0.0:53317".parse::<SocketAddr>().unwrap().into())?;
            let u: UdpSocket = s.into();
            u.join_multicast_v4(
                &"224.0.0.167".parse().unwrap(),
                &std::net::Ipv4Addr::UNSPECIFIED,
            )?;
            u.set_nonblocking(true)?;
            Ok(u)
        })();
        let sock = match sock {
            Ok(s) => s,
            Err(e) => {
                let _ = tx.send(Event::Status(format!(
                    "组播不可用，请检查防火墙和网络权限：{e}"
                )));
                return;
            }
        };
        let mut announcement = info.clone();
        announcement["announce"] = json!(true);
        let mut last = Instant::now() - Duration::from_secs(10);
        let mut buf = [0u8; 8192];
        let mut warned = false;
        while !stop.load(Ordering::Relaxed) {
            if last.elapsed() >= Duration::from_secs(4) {
                if let Err(e) =
                    sock.send_to(announcement.to_string().as_bytes(), "224.0.0.167:53317")
                {
                    if !warned {
                        let _ = tx.send(Event::Status(format!("组播发送失败，请检查防火墙：{e}")));
                        warned = true;
                    }
                }
                last = Instant::now();
            }
            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                if let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) {
                    if v["fingerprint"].as_str() == Some(&id) {
                        continue;
                    }
                    if let Some(p) = peer(&v, from.ip()) {
                        let _ = tx.send(Event::Peer(p));
                    }
                }
            }
            while let Ok((s, from)) = listener.accept() {
                if let Ok(Some(v)) = register(s, &info) {
                    if v["fingerprint"].as_str() != Some(&id) {
                        // Register bodies may omit port and protocol. The sender's TCP
                        // source port is not a listening port, so require advertised values.
                        if let Some(p) = peer(&v, from.ip()) {
                            let _ = tx.send(Event::Peer(p));
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    });
}
trait Io: Read + Write {}
impl<T: Read + Write> Io for T {}
struct Wait<'a> {
    stream: &'a mut dyn Io,
    stop: &'a AtomicBool,
    deadline: Instant,
}
impl Read for Wait<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionAborted,
                    "已取消",
                ));
            }
            if Instant::now() >= self.deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "等待接收端超时",
                ));
            }
            match self.stream.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue
                }
                result => return result,
            }
        }
    }
}
fn connect(p: &Peer) -> Result<Box<dyn Io>, String> {
    let tcp = TcpStream::connect_timeout(&p.addr, Duration::from_secs(4))
        .map_err(|e| format!("连接失败：{e}"))?;
    tcp.set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    tcp.set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    let monitor = tcp.try_clone().map_err(|e| e.to_string())?;
    if !p.https {
        monitor
            .set_read_timeout(Some(Duration::from_millis(250)))
            .map_err(|e| e.to_string())?;
        return Ok(Box::new(tcp));
    }
    // LocalSend uses self-signed certificates. Verify the advertised SHA-256
    // fingerprint before sending any HTTP bytes.
    let tls = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| e.to_string())?
        .connect(&p.addr.ip().to_string(), tcp)
        .map_err(|e| format!("TLS 连接失败：{e}"))?;
    let cert = tls
        .peer_certificate()
        .map_err(|e| e.to_string())?
        .ok_or("缺少 TLS 证书")?;
    let der = cert.to_der().map_err(|e| e.to_string())?;
    let hash = format!("{:x}", Sha256::digest(der));
    if hash != p.fingerprint {
        return Err("设备证书指纹不匹配，已停止发送".into());
    }
    monitor
        .set_read_timeout(Some(Duration::from_millis(250)))
        .map_err(|e| e.to_string())?;
    Ok(Box::new(tls))
}
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn status_error(code: u16) -> String {
    match code {
        401 => "接收端需要 PIN，当前版本不支持输入 PIN".into(),
        403 => "接收端拒绝了请求".into(),
        409 => "接收端正忙".into(),
        429 => "请求过于频繁".into(),
        _ => format!("接收端返回 HTTP {code}"),
    }
}
fn transfer(
    p: &Peer,
    path: &Path,
    id: &str,
    port: u16,
    stop: &AtomicBool,
    tx: &Sender<Event>,
) -> Result<(), String> {
    if stop.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let data = fs::read(path).map_err(|e| format!("读取截图失败：{e}"))?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("无效文件名")?;
    let meta=json!({"info":info(port,id),"files":{"1":{"id":"1","fileName":name,"size":data.len(),"fileType":"image/png","sha256":format!("{:x}",Sha256::digest(&data))}}}).to_string();
    let mut s = connect(p)?;
    request_bytes(
        &mut s,
        "POST",
        "/api/localsend/v2/prepare-upload",
        p.addr,
        meta.as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    let (code, body) = response(&mut Wait {
        stream: &mut *s,
        stop,
        deadline: Instant::now() + Duration::from_secs(120),
    })?;
    if code == 204 {
        return Ok(());
    }
    if code != 200 {
        return Err(status_error(code));
    }
    let v: Value = serde_json::from_slice(&body).map_err(|_| "无效的发送会话")?;
    let session = v["sessionId"].as_str().ok_or("缺少会话 ID")?;
    let token = v["files"]["1"].as_str().ok_or("接收端未接受图片")?;
    let cancel = || {
        if let Ok(mut c) = connect(p) {
            let url = format!("/api/localsend/v2/cancel?sessionId={}", encode(session));
            let _ = request_bytes(&mut c, "POST", &url, p.addr, &[]);
        }
    };
    let result = (|| {
        if stop.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let mut s = connect(p)?;
        let url = format!(
            "/api/localsend/v2/upload?sessionId={}&fileId=1&token={}",
            encode(session),
            encode(token)
        );
        write!(s,"POST {url} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",p.addr,data.len()).map_err(|e|e.to_string())?;
        let mut sent = 0;
        for chunk in data.chunks(32768) {
            if stop.load(Ordering::Relaxed) {
                return Err("已取消".into());
            }
            s.write_all(chunk).map_err(|e| e.to_string())?;
            sent += chunk.len();
            let _ = tx.send(Event::Progress(sent, data.len()));
        }
        let (code, _) = response(&mut Wait {
            stream: &mut *s,
            stop,
            deadline: Instant::now() + Duration::from_secs(20),
        })?;
        if code == 200 {
            Ok(())
        } else {
            Err(status_error(code))
        }
    })();
    if result.is_err() {
        cancel();
    }
    result
}
pub fn send(
    p: Peer,
    path: PathBuf,
    id: String,
    port: u16,
    stop: Arc<AtomicBool>,
    tx: Sender<Event>,
) {
    std::thread::spawn(move || {
        let result = transfer(&p, &path, &id, port, &stop, &tx);
        let _ = tx.send(Event::Done(result));
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_discovery() {
        let ip = "127.0.0.1".parse().unwrap();
        let mut v = info(1234, "abc");
        assert!(peer(&v, ip).is_some());
        v["protocol"] = json!("https");
        assert!(peer(&v, ip).is_none());
        v["fingerprint"] = json!("ab".repeat(32));
        assert!(peer(&v, ip).is_some());
        v["port"] = json!(0);
        assert!(peer(&v, ip).is_none());
        assert_eq!(encode("a b&"), "a%20b%26");
    }
}

#[cfg(test)]
mod protocol_tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    fn read_request(s: &mut dyn Io) -> (String, Vec<u8>) {
        let mut r = BufReader::new(s);
        let mut first = String::new();
        r.read_line(&mut first).unwrap();
        let mut len = 0;
        loop {
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            if line == "\r\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    len = v.trim().parse().unwrap();
                }
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).unwrap();
        (first, body)
    }
    #[test]
    fn sends_only_after_prepare() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let path =
            std::env::temp_dir().join(format!("bettershot-test-{}.png", uuid::Uuid::new_v4()));
        let bytes = b"synthetic image bytes".to_vec();
        fs::write(&path, &bytes).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let (line, body) = read_request(&mut s);
            assert!(line.contains("/prepare-upload"));
            let v: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(v["files"]["1"]["fileType"], "image/png");
            let response = r#"{"sessionId":"s","files":{"1":"t"}}"#;
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
            drop(s);
            let (mut s, _) = listener.accept().unwrap();
            let (line, body) = read_request(&mut s);
            assert!(line.contains("/upload?sessionId=s&fileId=1&token=t"));
            assert_eq!(body, bytes);
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
        });
        let (tx, _) = std::sync::mpsc::channel();
        let p = Peer {
            alias: "test".into(),
            addr,
            https: false,
            fingerprint: "test".into(),
        };
        assert!(transfer(&p, &path, "test", 53317, &AtomicBool::new(false), &tx).is_ok());
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn accepts_chunked_json() {
        let mut input =
            &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n"[..];
        let (status, body) = response(&mut input).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"{}");
    }
}

#[cfg(test)]
mod tls_tests {
    use super::*;
    #[test]
    fn verifies_self_signed_certificate_before_http() {
        use std::os::windows::process::CommandExt;
        let path =
            std::env::temp_dir().join(format!("bettershot-tls-{}.pfx", uuid::Uuid::new_v4()));
        let cer = path.with_extension("cer");
        let script = r#"
$ErrorActionPreference='Stop'
$rsa=[System.Security.Cryptography.RSA]::Create(2048)
$req=[System.Security.Cryptography.X509Certificates.CertificateRequest]::new('CN=BetterShot Test',$rsa,[System.Security.Cryptography.HashAlgorithmName]::SHA256,[System.Security.Cryptography.RSASignaturePadding]::Pkcs1)
$cert=$req.CreateSelfSigned([DateTimeOffset]::Now.AddMinutes(-1),[DateTimeOffset]::Now.AddMinutes(10))
[IO.File]::WriteAllBytes($env:BS_TEST_PFX,$cert.Export([System.Security.Cryptography.X509Certificates.X509ContentType]::Pfx,'test'))
[IO.File]::WriteAllBytes($env:BS_TEST_CER,$cert.RawData)
$cert.Dispose();$rsa.Dispose()
"#;
        let status = std::process::Command::new("powershell.exe")
            .creation_flags(0x08000000)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("BS_TEST_PFX", &path)
            .env("BS_TEST_CER", &cer)
            .status()
            .unwrap();
        assert!(status.success());
        let pfx = fs::read(&path).unwrap();
        let der = fs::read(&cer).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_file(cer).unwrap();
        let acceptor =
            native_tls::TlsAcceptor::new(native_tls::Identity::from_pkcs12(&pfx, "test").unwrap())
                .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (s, _) = listener.accept().unwrap();
            let mut tls = acceptor.accept(s).unwrap();
            let mut b = [0];
            assert_eq!(tls.read(&mut b).unwrap(), 1);
            assert_eq!(b[0], b'X');
            drop(tls);
            let (s, _) = listener.accept().unwrap();
            let mut tls = acceptor.accept(s).unwrap();
            let mut b = [0];
            assert!(tls.read(&mut b).unwrap_or(0) == 0);
        });
        let mut p = Peer {
            alias: "test".into(),
            addr,
            https: true,
            fingerprint: format!("{:x}", Sha256::digest(der)),
        };
        connect(&p).unwrap().write_all(b"X").unwrap();
        p.fingerprint = "00".repeat(32);
        assert!(connect(&p).is_err());
        server.join().unwrap();
    }
}
