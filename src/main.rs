//! Takip ekranı ses testi sunucusu.
//! Panel (bilgisayar): http://<ip>:8080/
//! TV ekranı:          http://<ip>:8080/tv
//! Sadece Rust standart kütüphanesi kullanır, ek paket gerekmez.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PANEL_HTML: &str = include_str!("panel.html");
const TV_HTML: &str = include_str!("tv.html");
const DING_MP3: &[u8] = include_bytes!("ding.mp3");

#[derive(Default)]
struct State {
    /// Her değişiklikte artan sayaç.
    seq: u64,
    /// Son olay: "add", "ready", "done", "clear".
    last_event: String,
    /// Son olaydaki numara.
    last_number: String,
    preparing: Vec<String>,
    ready: Vec<String>,
    called: Vec<String>,
    /// TV'den gelen son kayıtlar (panelde gösterilir).
    tv_logs: Vec<String>,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);

    let listener = match TcpListener::bind(("0.0.0.0", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Port {port} açılamadı: {e}");
            eprintln!("Başka port dene: takip-test 8081");
            std::process::exit(1);
        }
    };

    let ip = local_ip().unwrap_or_else(|| "BILGISAYAR-IP".into());
    println!("==============================================");
    println!(" Takip ses testi sunucusu çalışıyor");
    println!(" Panel (bu bilgisayar): http://{ip}:{port}/");
    println!(" TV ekranı (TV'de aç) : http://{ip}:{port}/tv");
    println!(" Kapatmak için: Ctrl+C");
    println!("==============================================");

    let shared: Shared = Arc::new((Mutex::new(State::default()), Condvar::new()));

    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let sh = shared.clone();
                thread::spawn(move || {
                    let _ = handle(s, sh);
                });
            }
            Err(e) => eprintln!("Bağlantı hatası: {e}"),
        }
    }
}

/// Yerel ağ IP'sini bulur (paket göndermez, sadece yönlendirme tablosuna bakar).
fn local_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    Some(sock.local_addr().ok()?.ip().to_string())
}

struct Request {
    method: String,
    path: String,
    query: String,
    body: String,
}

fn read_request(stream: &TcpStream) -> Option<Request> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();

    let mut content_length = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).ok()? == 0 {
            break;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    let mut body = vec![0u8; content_length.min(64 * 1024)];
    if !body.is_empty() {
        reader.read_exact(&mut body).ok()?;
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    Some(Request {
        method,
        path,
        query,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn query_param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| url_decode(v))
    })
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    out.push(b);
                    i += 2;
                } else {
                    out.push(b'%');
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

fn remove_everywhere(st: &mut State, number: &str) {
    st.preparing.retain(|n| n != number);
    st.ready.retain(|n| n != number);
    st.called.retain(|n| n != number);
}

fn json_list(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|n| format!("\"{}\"", json_escape(n))).collect();
    format!("[{}]", items.join(","))
}

fn respond(mut stream: &TcpStream, status: &str, ctype: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle(stream: TcpStream, shared: Shared) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let Some(req) = read_request(&stream) else { return Ok(()) };
    let (lock, cvar) = &*shared;

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/panel") => {
            respond(&stream, "200 OK", "text/html; charset=utf-8", PANEL_HTML.as_bytes())
        }
        ("GET", "/tv") => respond(&stream, "200 OK", "text/html; charset=utf-8", TV_HTML.as_bytes()),
        ("GET", "/ding.mp3") => respond(&stream, "200 OK", "audio/mpeg", DING_MP3),

        // Panel: sipariş işlemi (add = hazırlanıyor, ready = hazır + ses, done = çağrıldı, clear = temizle).
        ("POST", "/api/action") => {
            let kind = query_param(&req.body, "type").unwrap_or_default();
            let number: String = query_param(&req.body, "number")
                .unwrap_or_default()
                .trim()
                .chars()
                .take(12)
                .collect();
            let seq = {
                let mut st = lock.lock().unwrap();
                match kind.as_str() {
                    "add" if !number.is_empty() => {
                        remove_everywhere(&mut st, &number);
                        st.preparing.push(number.clone());
                    }
                    "ready" if !number.is_empty() => {
                        remove_everywhere(&mut st, &number);
                        st.ready.insert(0, number.clone());
                    }
                    "done" if !number.is_empty() => {
                        remove_everywhere(&mut st, &number);
                        st.called.insert(0, number.clone());
                        st.called.truncate(12);
                    }
                    "clear" => {
                        st.preparing.clear();
                        st.ready.clear();
                        st.called.clear();
                    }
                    _ => {
                        drop(st);
                        return respond(&stream, "400 Bad Request", "application/json", b"{\"ok\":false}");
                    }
                }
                st.seq += 1;
                st.last_event = kind.clone();
                st.last_number = number.clone();
                st.seq
            };
            cvar.notify_all();
            println!("[panel] {kind} #{number} (olay {seq})");
            respond(&stream, "200 OK", "application/json", format!("{{\"ok\":true,\"seq\":{seq}}}").as_bytes())
        }

        // TV / panel: değişiklik olana kadar bekle (long polling, en fazla 20 sn).
        ("GET", "/api/poll") => {
            // "since" yoksa hemen yanıt ver (sayfa ilk açıldığında).
            let since: Option<u64> = query_param(&req.query, "since").and_then(|s| s.parse().ok());
            let since = since.unwrap_or(u64::MAX);
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut st = lock.lock().unwrap();
            while since != u64::MAX && st.seq <= since {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                st = cvar.wait_timeout(st, deadline - now).unwrap().0;
            }
            let body = format!(
                "{{\"seq\":{},\"event\":\"{}\",\"number\":\"{}\",\"preparing\":{},\"ready\":{},\"called\":{}}}",
                st.seq,
                json_escape(&st.last_event),
                json_escape(&st.last_number),
                json_list(&st.preparing),
                json_list(&st.ready),
                json_list(&st.called)
            );
            drop(st);
            respond(&stream, "200 OK", "application/json", body.as_bytes())
        }

        // TV: ses sonucunu sunucuya bildir (panelde ve konsolda görünür).
        ("POST", "/api/log") => {
            let msg: String = req.body.chars().take(300).collect();
            println!("[TV] {msg}");
            {
                let mut st = lock.lock().unwrap();
                st.tv_logs.push(msg);
                let n = st.tv_logs.len();
                if n > 50 {
                    st.tv_logs.drain(0..n - 50);
                }
            }
            respond(&stream, "200 OK", "application/json", b"{\"ok\":true}")
        }

        ("GET", "/api/logs") => {
            let st = lock.lock().unwrap();
            let items: Vec<String> = st.tv_logs.iter().map(|l| format!("\"{}\"", json_escape(l))).collect();
            let body = format!("[{}]", items.join(","));
            drop(st);
            respond(&stream, "200 OK", "application/json", body.as_bytes())
        }

        _ => respond(&stream, "404 Not Found", "text/plain; charset=utf-8", "Bulunamadı".as_bytes()),
    }
}
