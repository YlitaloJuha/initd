//! Serve a single in-memory snapshot to the same web-only view as other tabs.
//! No workspace paths are resolved, even when the document links to them.
use std::{
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::Duration,
};

pub(in crate::ui) struct Page {
    pub url: String,
    // Dropping the tab disconnects the worker.
    _lifetime: mpsc::Sender<()>,
}

impl Page {
    pub fn start(text: &str) -> io::Result<Self> {
        let socket = TcpListener::bind(("127.0.0.1", 0))?;
        socket.set_nonblocking(true)?;
        let host = socket.local_addr()?.to_string();
        let path = format!("/{}/preview.html", uuid::Uuid::new_v4());
        let url = format!("http://{host}{path}");
        let (tx, rx) = mpsc::channel();
        let text = text.to_owned();
        std::thread::Builder::new()
            .name("HTML preview".into())
            .spawn(move || {
                while !matches!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                    match socket.accept() {
                        Ok((stream, _)) => {
                            let _ = serve(stream, &host, &path, &text);
                        }
                        // Nothing waiting, or a passing error such as a client that left.
                        Err(_) => {
                            if matches!(
                                rx.recv_timeout(Duration::from_millis(80)),
                                Err(mpsc::RecvTimeoutError::Disconnected)
                            ) {
                                break;
                            }
                        }
                    }
                }
            })?;
        Ok(Self { url, _lifetime: tx })
    }
}

fn serve(mut stream: TcpStream, host: &str, path: &str, body: &str) -> io::Result<()> {
    use std::io::Read;
    let timeout = Some(Duration::from_secs(2));
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut lines = BufReader::new((&stream).take(16_384)).lines();
    let mut valid = lines.next().transpose()? == Some(format!("GET {path} HTTP/1.1"));
    let mut served_host = None;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            if !valid || served_host.as_deref() != Some(host) {
                return stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                );
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
                X-Content-Type-Options: nosniff\r\nConnection: close\r\n\
                Content-Security-Policy: sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n\
                Content-Length: {}\r\n\r\n",
                body.len()
            )?;
            return stream.write_all(body.as_bytes());
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("host")
        {
            valid &= served_host.is_none();
            served_host = Some(value.trim().to_owned());
        }
    }
    Ok(())
}

#[test]
fn preview_serves_only_the_snapshot_on_its_own_address() -> io::Result<()> {
    use std::io::Read;
    let html = "<h1>Updated · unsaved</h1><svg></svg>";
    let page = Page::start(html)?;
    let (host, path) = page
        .url
        .strip_prefix("http://")
        .unwrap()
        .split_once('/')
        .unwrap();
    let get = |path: &str, header: &str| -> io::Result<String> {
        let mut s = TcpStream::connect(host)?;
        s.set_read_timeout(Some(Duration::from_secs(120)))?;
        write!(s, "GET /{path} HTTP/1.1\r\nHost: {header}\r\n\r\n")?;
        let mut response = String::new();
        s.read_to_string(&mut response)?;
        Ok(response)
    };
    let res = get(path, host)?;
    assert!(res.ends_with(html) && res.contains("sandbox; default-src 'none'"));
    assert!(get(path, "example.org")?.contains("404 Not Found"));
    assert!(get("../file", host)?.contains("404 Not Found"));
    assert!(get(path, &format!("example.org\r\nHost: {host}"))?.contains("404 Not Found"));
    Ok(())
}
