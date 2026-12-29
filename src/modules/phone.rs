//! "Send to phone": a page on the home network with the files you picked, for ten minutes.
//! Read docs/SEND_TO_PHONE.md first: it lists what this must never do.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the page stays up.
pub const LASTS: Duration = Duration::from_secs(600);
/// Connections served at the same time.
const AT_ONCE: usize = 8;
/// Largest request.
const HEAD: usize = 8 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);

const NO_NETWORK: &str = "No home network found";
const PUBLIC: &str = "Windows calls this network public.\nAt home? Set it to private in Windows";
const NO_FILES: &str = "Nothing to send. Zip folders first";

struct Item {
    path: String,
    name: String,
}

struct Shared {
    /// "192.168.1.23:50123"
    host: String,
    token: String,
    items: Vec<Item>,
    end: Instant,
    stop: AtomicBool,
    busy: AtomicUsize,
    /// The one device that is served, once it has opened the page.
    guest: Mutex<Option<IpAddr>>,
    sent: AtomicUsize,
}

impl Shared {
    fn over(&self) -> bool {
        self.stop.load(SeqCst) || Instant::now() >= self.end
    }

    /// Lets in the first device that knows the address, and nobody after it.
    fn welcome(&self, who: IpAddr) -> bool {
        self.guest
            .lock()
            .is_ok_and(|mut g| *g.get_or_insert(who) == who)
    }
}

/// A page that is up. Dropping this takes it down.
pub struct Page(Arc<Shared>);

impl Drop for Page {
    fn drop(&mut self) {
        self.0.stop.store(true, SeqCst);
    }
}

/// What the shelf shows about it.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub url: String,
    pub files: usize,
    pub sent: usize,
    pub opened: bool,
    pub left: Duration,
}

impl Page {
    /// `None` once the time is up.
    pub fn view(&self) -> Option<View> {
        let s = &self.0;
        (!s.over()).then(|| View {
            url: format!("http://{}/{}/", s.host, s.token),
            files: s.items.len(),
            sent: s.sent.load(SeqCst),
            opened: s.guest.lock().is_ok_and(|g| g.is_some()),
            left: s.end.saturating_duration_since(Instant::now()),
        })
    }
}

/// Puts the page up on the private network. Asks Windows a few things, so call it off the UI thread.
pub fn start(paths: &[String]) -> Result<Page, &'static str> {
    let items: Vec<Item> = paths
        .iter()
        .filter(|p| std::path::Path::new(p).is_file())
        .map(|p| Item {
            path: p.clone(),
            name: p.rsplit('\\').next().unwrap_or(p).to_string(),
        })
        .collect();
    if items.is_empty() {
        return Err(NO_FILES);
    }
    let (ip, bits) = private_address()?;
    serve(ip, bits, items, LASTS)
}

fn serve(ip: Ipv4Addr, bits: u8, items: Vec<Item>, lasts: Duration) -> Result<Page, &'static str> {
    const FAILED: &str = "Windows wouldn't open a port";
    let listener = TcpListener::bind((ip, 0)).map_err(|_| FAILED)?;
    let host = listener.local_addr().map_err(|_| FAILED)?.to_string();
    listener.set_nonblocking(true).map_err(|_| FAILED)?;
    let shared = Arc::new(Shared {
        host,
        token: token().ok_or("Windows gave no random numbers")?,
        items,
        end: Instant::now() + lasts,
        stop: AtomicBool::new(false),
        busy: AtomicUsize::new(0),
        guest: Mutex::new(None),
        sent: AtomicUsize::new(0),
    });
    let s = shared.clone();
    std::thread::Builder::new()
        .name("inkpill-phone".into())
        .spawn(move || {
            while !s.over() {
                let Ok((stream, from)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                if !near(from, ip, bits) || s.busy.load(SeqCst) >= AT_ONCE {
                    continue;
                }
                s.busy.fetch_add(1, SeqCst);
                let c = s.clone();
                let ran = std::thread::Builder::new()
                    .name("inkpill-phone".into())
                    .spawn(move || {
                        let _ = answer(stream, from.ip(), &c);
                        c.busy.fetch_sub(1, SeqCst);
                    });
                if ran.is_err() {
                    s.busy.fetch_sub(1, SeqCst);
                }
            }
        })
        .map_err(|_| FAILED)?;
    Ok(Page(shared))
}

/// 128 random bits as 26 small letters and digits.
fn token() -> Option<String> {
    use windows::Win32::Security::Cryptography::{
        BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    };
    let mut raw = [0u8; 16];
    if unsafe { BCryptGenRandom(None, &mut raw, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_err() {
        return None;
    }
    let n = u128::from_le_bytes(raw);
    Some(
        (0..26)
            .map(|i| b"abcdefghijkmnpqrstuvwxyz23456789"[(n >> (i * 5)) as usize & 31] as char)
            .collect(),
    )
}

fn is_private(ip: Ipv4Addr) -> bool {
    ip.is_private() && !ip.is_loopback()
}

/// The caller is on the same piece of network as `ip`.
fn near(from: SocketAddr, ip: Ipv4Addr, bits: u8) -> bool {
    let mask = u32::MAX.checked_shl(32 - bits.min(32) as u32).unwrap_or(0);
    match from.ip() {
        IpAddr::V4(f) => bits >= 8 && u32::from(f) & mask == u32::from(ip) & mask,
        IpAddr::V6(_) => false,
    }
}

/// This PC's address on a network that Windows calls private or a domain, with its prefix length.
fn private_address() -> Result<(Ipv4Addr, u8), &'static str> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::NetworkListManager::{
        INetworkListManager, NetworkListManager, NLM_NETWORK_CATEGORY_PUBLIC,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let nlm: INetworkListManager =
            CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).map_err(|_| NO_NETWORK)?;
        let list = nlm.GetNetworkConnections().map_err(|_| NO_NETWORK)?;
        let mut trusted = Vec::new();
        let mut sorry = NO_NETWORK;
        loop {
            let mut one = [None];
            let mut got = 0;
            if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(c) = one[0].take() else { break };
            let public = c
                .GetNetwork()
                .and_then(|n| n.GetCategory())
                .map_or(true, |k| k == NLM_NETWORK_CATEGORY_PUBLIC);
            if public {
                sorry = PUBLIC;
            }
            if let (false, Ok(id)) = (public, c.GetAdapterId()) {
                trusted.push(format!("{{{id:?}}}").to_ascii_uppercase());
            }
        }
        let mut size = 32 * 1024u32;
        // Eight-byte pieces keep the structures aligned.
        let mut buf = vec![0u64; size as usize / 8];
        let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        if GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) != 0 {
            return Err(NO_NETWORK);
        }
        let mut at = first as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(a) = at.as_ref() {
            at = a.Next;
            // Cable (6) or Wi-Fi (71) that is up. VPNs are other people's networks.
            if !matches!(a.IfType, 6 | 71) || a.OperStatus.0 != 1 {
                continue;
            }
            let name = a
                .AdapterName
                .to_string()
                .unwrap_or_default()
                .to_ascii_uppercase();
            if !trusted.contains(&name) {
                continue;
            }
            let mut u = a.FirstUnicastAddress as *const windows::Win32::NetworkManagement::IpHelper::IP_ADAPTER_UNICAST_ADDRESS_LH;
            while let Some(one) = u.as_ref() {
                u = one.Next;
                if let Some(sa) = (one.Address.lpSockaddr as *const SOCKADDR_IN)
                    .as_ref()
                    .filter(|s| s.sin_family == AF_INET)
                {
                    let ip = Ipv4Addr::from(u32::from_be(sa.sin_addr.S_un.S_addr));
                    if is_private(ip) {
                        return Ok((ip, one.OnLinkPrefixLength));
                    }
                }
            }
        }
        Err(sorry)
    }
}

#[derive(Debug, PartialEq)]
enum Want {
    Page,
    File(usize),
}

/// Reads the request line and headers. `None` = not one of ours, which gets no answer.
fn understand(head: &str, host: &str, token: &str, files: usize) -> Option<(bool, Want)> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let body = match first.next()? {
        "GET" => true,
        "HEAD" => false,
        _ => return None,
    };
    let path = first.next()?.strip_prefix('/')?;
    if !first.next()?.starts_with("HTTP/1.") || first.next().is_some() {
        return None;
    }
    let mut hosts = lines
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.eq_ignore_ascii_case("host"));
    if hosts.next()?.1.trim() != host || hosts.next().is_some() {
        return None;
    }
    let (t, rest) = path.split_once('/')?;
    // Takes the same time wherever the first difference is.
    let same = t.len() == token.len()
        && t.bytes()
            .zip(token.bytes())
            .fold(0, |d, (a, b)| d | (a ^ b))
            == 0;
    if !same {
        return None;
    }
    if rest.is_empty() {
        return Some((body, Want::Page));
    }
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse()
        .ok()
        .filter(|i| *i < files)
        .map(|i| (body, Want::File(i)))
}

fn answer(mut s: TcpStream, who: IpAddr, on: &Shared) -> std::io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.set_write_timeout(Some(PATIENCE))?;
    let began = Instant::now();
    let mut head = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut buf[..2048])?;
        if n == 0 || head.len() + n > HEAD || began.elapsed() > PATIENCE || on.over() {
            return Ok(());
        }
        head.extend_from_slice(&buf[..n]);
    }
    let head = String::from_utf8_lossy(&head);
    let Some((body, want)) = understand(&head, &on.host, &on.token, on.items.len()) else {
        return Ok(());
    };
    if !on.welcome(who) {
        return Ok(());
    }
    const ALWAYS: &str = "Connection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\r\n";
    match want {
        Want::Page => {
            let html = page(&on.items);
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n{ALWAYS}", html.len())?;
            if body {
                s.write_all(html.as_bytes())?;
            }
        }
        Want::File(i) => {
            let it = &on.items[i];
            let Ok(mut f) = std::fs::File::open(&it.path) else {
                return write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n{ALWAYS}");
            };
            let len = f.metadata()?.len();
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {len}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\n{ALWAYS}",
                kind(&it.name),
                encoded(&it.name)
            )?;
            if body {
                let mut left = len;
                while left > 0 {
                    if on.over() {
                        return Ok(());
                    }
                    let most = left.min(buf.len() as u64) as usize;
                    let n = f.read(&mut buf[..most])?;
                    if n == 0 {
                        return Ok(());
                    }
                    s.write_all(&buf[..n])?;
                    left -= n as u64;
                }
                on.sent.fetch_add(1, SeqCst);
            }
        }
    }
    s.flush()?;
    // Closing with unread input would reset the connection and could cut off the end.
    let _ = s.shutdown(std::net::Shutdown::Write);
    let _ = s.read(&mut buf);
    Ok(())
}

/// Pictures and videos by their own type, so that a phone offers its photo library.
fn kind(name: &str) -> &'static str {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn encoded(name: &str) -> String {
    name.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(items: &[Item]) -> String {
    let rows: String = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let size = std::fs::metadata(&it.path)
                .map(|m| crate::modules::shelf::size_label(m.len()))
                .unwrap_or_default();
            format!(
                "<li><a href=\"{i}\"><b>{}</b><span>{size}</span></a>",
                escaped(&it.name)
            )
        })
        .collect();
    format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>From your PC</title>\
         <style>:root{{color-scheme:light dark}}body{{font:17px/1.4 system-ui;max-width:34em;margin:0 auto;padding:2em 1em}}h1{{font-size:1.4em}}\
         ul{{list-style:none;padding:0}}a{{display:flex;gap:1em;justify-content:space-between;padding:1em 0;border-top:1px solid #8885;text-decoration:none;color:inherit}}\
         b{{overflow-wrap:anywhere}}span,p{{opacity:.65;white-space:nowrap}}p{{white-space:normal}}</style>\
         <h1>From your PC</h1><ul>{rows}</ul><p>Tap a file to save it. This page goes away after ten minutes."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "abcdefghijkmnpqrstuvwxyz23";
    const H: &str = "192.168.1.5:5000";

    fn ask(line: &str, host: &str) -> Option<(bool, Want)> {
        understand(
            &format!("{line}\r\nHost: {host}\r\nAccept: */*\r\n\r\n"),
            H,
            T,
            2,
        )
    }

    #[test]
    fn only_the_exact_address_is_understood() {
        assert_eq!(
            ask(&format!("GET /{T}/ HTTP/1.1"), H),
            Some((true, Want::Page))
        );
        assert_eq!(
            ask(&format!("HEAD /{T}/1 HTTP/1.1"), H),
            Some((false, Want::File(1)))
        );
        for bad in [
            "GET / HTTP/1.1".to_string(),
            format!("GET /{T} HTTP/1.1"),
            format!("GET /{}/ HTTP/1.1", &T[1..]),
            format!("GET /{}a/ HTTP/1.1", &T[..25]),
            format!("GET /{}/ HTTP/1.1", T.to_uppercase()),
            format!("GET /{T}/2 HTTP/1.1"),
            format!("GET /{T}/+1 HTTP/1.1"),
            format!("GET /{T}/99999999999999999999999 HTTP/1.1"),
            format!("GET /{T}/../../Windows/win.ini HTTP/1.1"),
            format!("GET /{T}/0/x HTTP/1.1"),
            format!("GET /{T}/%30 HTTP/1.1"),
            format!("POST /{T}/ HTTP/1.1"),
            format!("GET http://{H}/{T}/ HTTP/1.1"),
            format!("GET /{T}/"),
            format!("GET /{T}/ HTTP/1.1 x"),
            String::new(),
        ] {
            assert_eq!(ask(&bad, H), None, "{bad}");
        }
        // A name that was pointed at this PC, no name, and two names.
        assert_eq!(
            ask(&format!("GET /{T}/ HTTP/1.1"), "evil.example:5000"),
            None
        );
        assert_eq!(
            understand(&format!("GET /{T}/ HTTP/1.1\r\n\r\n"), H, T, 2),
            None
        );
        assert_eq!(ask(&format!("GET /{T}/ HTTP/1.1\r\nHost: {H}"), H), None);
    }

    #[test]
    fn only_neighbours_get_in() {
        let ip = Ipv4Addr::new(192, 168, 1, 5);
        let from = |s: &str| SocketAddr::new(s.parse().unwrap(), 1);
        assert!(near(from("192.168.1.200"), ip, 24));
        for far in ["192.168.2.1", "8.8.8.8", "::1", "::ffff:192.168.1.9"] {
            assert!(!near(from(far), ip, 24), "{far}");
        }
        assert!(
            !near(from("192.168.1.9"), ip, 0),
            "an unknown prefix lets nobody in"
        );
        for (ip, ok) in [
            ("192.168.0.4", true),
            ("10.1.1.1", true),
            ("172.16.0.1", true),
            ("172.32.0.1", false),
            ("8.8.8.8", false),
            ("169.254.1.1", false),
            ("127.0.0.1", false),
            ("0.0.0.0", false),
        ] {
            assert_eq!(is_private(ip.parse().unwrap()), ok, "{ip}");
        }
    }

    #[test]
    fn addresses_are_never_the_same() {
        let all: std::collections::HashSet<String> = (0..200).map(|_| token().unwrap()).collect();
        assert_eq!(all.len(), 200);
        assert!(all.iter().all(|t| t.len() == 26));
        // The longest address still fits the code.
        assert!(format!("http://255.255.255.255:65535/{T}/").len() <= crate::modules::qr::MOST);
    }

    #[test]
    fn names_cannot_become_code() {
        let it = Item {
            path: "C:\\nope".into(),
            name: "<img src=x onerror='a()'>&\".html".into(),
        };
        let html = page(&[it]);
        assert!(html.contains("&lt;img src=x onerror=&#39;a()&#39;&gt;&amp;&quot;.html"));
        assert_eq!(encoded("a b\r\nX: ü.txt"), "a%20b%0D%0AX%3A%20%C3%BC.txt");
        assert_eq!(kind("x.html"), "application/octet-stream");
        assert_eq!(kind("x.svg"), "application/octet-stream");
    }

    fn fetch(host: &str, request: &str) -> Vec<u8> {
        let mut c = TcpStream::connect(host).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        c.write_all(request.as_bytes()).unwrap();
        let mut out = Vec::new();
        let _ = c.read_to_end(&mut out);
        out
    }

    /// The whole thing on this PC only, where no firewall asks.
    #[test]
    fn page_serves_its_files_and_goes_away() {
        let path = std::env::temp_dir().join(format!("inkpill phone {}.bin", std::process::id()));
        let data: Vec<u8> = (0..300_000u32).map(|i| (i * 7) as u8).collect();
        std::fs::write(&path, &data).unwrap();
        let item = Item {
            path: path.to_string_lossy().into_owned(),
            name: "a b.bin".into(),
        };
        let p = serve(
            Ipv4Addr::LOCALHOST,
            32,
            vec![item],
            Duration::from_millis(2500),
        )
        .unwrap();
        let v = p.view().unwrap();
        assert!(!v.opened);
        let (host, tok) = (p.0.host.clone(), p.0.token.clone());
        let get = |path: &str| {
            fetch(
                &host,
                &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n"),
            )
        };

        assert!(get("/").is_empty(), "a scan gets nothing");
        assert!(get(&format!("/{T}/")).is_empty());
        assert!(!p.view().unwrap().opened);

        let html = String::from_utf8(get(&format!("/{tok}/"))).unwrap();
        assert!(
            html.starts_with("HTTP/1.1 200 OK")
                && html.contains("a b.bin")
                && html.contains("default-src 'none'")
        );
        assert!(p.view().unwrap().opened);

        let file = get(&format!("/{tok}/0"));
        let at = file.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(file[at..] == data[..]);
        assert!(String::from_utf8_lossy(&file[..at]).contains("filename*=UTF-8''a%20b.bin"));
        assert_eq!(p.view().unwrap().sent, 1);

        assert!(p.0.welcome(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(
            !p.0.welcome("127.0.0.2".parse().unwrap()),
            "a second device gets nothing"
        );

        // Time runs out by itself.
        std::thread::sleep(Duration::from_millis(2800));
        assert!(p.view().is_none());
        assert!(TcpStream::connect(&host).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn stop_closes_the_port() {
        let p = serve(Ipv4Addr::LOCALHOST, 32, Vec::new(), LASTS).unwrap();
        let host = p.0.host.clone();
        assert!(TcpStream::connect(&host).is_ok());
        drop(p);
        std::thread::sleep(Duration::from_millis(400));
        assert!(TcpStream::connect(&host).is_err());
    }

    /// Says whether an address is found, not which. Opens no port.
    #[test]
    #[ignore = "asks this PC's network"]
    fn phone_network_live() {
        println!(
            "private network: {:?}",
            private_address().map(|(ip, bits)| (is_private(ip), bits))
        );
    }
}
