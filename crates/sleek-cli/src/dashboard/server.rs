//! Serve the dashboard to a local browser. Never use request data as a path.
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_HEADER: usize = 8 * 1024;
const IO_BUDGET: Duration = Duration::from_millis(750);

pub(super) fn serve(open_browser: bool) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|_| "could not listen on IPv4 loopback")?;
    let address = listener
        .local_addr()
        .map_err(|_| "no local dashboard address")?;
    let host = address.to_string();
    let url = format!("http://{host}");
    println!("Local dashboard: {url}/  (Ctrl+C to stop)");
    io::stdout()
        .flush()
        .map_err(|_| "could not print dashboard address")?;
    if open_browser && open(&url).is_err() {
        eprintln!("sleek: could not open a browser; use the printed loopback URL");
    }
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("local dashboard listener failed".into()),
        };
        if stream.peer_addr().is_ok_and(|peer| peer.ip().is_loopback()) {
            let _ = respond(stream, &host, &url);
        }
    }
    Ok(())
}

fn open(url: &str) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let mut command = Command::new(
            std::env::var_os("SystemRoot")
                .map(std::path::PathBuf::from)
                .ok_or_else(|| io::Error::other("SystemRoot unavailable"))?
                .join("System32")
                .join("rundll32.exe"),
        );
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let mut child = command
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || {
        if !child.wait().is_ok_and(|status| status.success()) {
            eprintln!("sleek: browser opener failed; use the printed loopback URL or --html");
        }
    });
    Ok(())
}

fn respond(mut stream: TcpStream, host: &str, origin: &str) -> io::Result<()> {
    stream.set_write_timeout(Some(IO_BUDGET))?;
    let mut bytes = [0; MAX_HEADER];
    let mut n = 0;
    let deadline = Instant::now() + IO_BUDGET;
    let (status, body) = loop {
        if n == bytes.len() {
            break (
                "431 Request Header Fields Too Large",
                "Request too large.".into(),
            );
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        stream.set_read_timeout(Some(remaining))?;
        let len = stream.read(&mut bytes[n..])?;
        if len == 0 {
            return Ok(());
        }
        n += len;
        let mut headers = [httparse::EMPTY_HEADER; 32];
        let mut req = httparse::Request::new(&mut headers);
        match req.parse(&bytes[..n]) {
            Ok(httparse::Status::Partial) => continue,
            Err(_) => break ("400 Bad Request", "Invalid request.".into()),
            Ok(httparse::Status::Complete(end)) => {
                if end != n || req.version != Some(1) || !allowed(&req, host, origin) {
                    break ("400 Bad Request", "Invalid request.".into());
                }
                if req.method != Some("GET") {
                    break ("405 Method Not Allowed", "Only GET is supported.".into());
                }
                let view = match req.path {
                    Some("/") => super::View::Auto,
                    Some("/paused") => super::View::Paused,
                    _ => break ("404 Not Found", "Not found.".into()),
                };
                break match super::observability::read_snapshot() {
                    Ok(snapshot) => (
                        "200 OK",
                        super::render(
                            &snapshot,
                            super::observability::enabled(),
                            view,
                            super::now_unix_ms(),
                        ),
                    ),
                    Err(_) => ("503 Service Unavailable", super::unavailable(view)),
                };
            }
        }
    };
    let mime = if matches!(status, "200 OK" | "503 Service Unavailable") {
        "text/html; charset=utf-8"
    } else {
        "text/plain; charset=utf-8"
    };
    // One bounded frame per response, no persistent connections or redirects.
    let response = format!("HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\nCross-Origin-Resource-Policy: same-origin\r\n\r\n{body}", body.len());
    let deadline = Instant::now() + IO_BUDGET;
    let mut pending = response.as_bytes();
    while !pending.is_empty() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        stream.set_write_timeout(Some(remaining))?;
        let sent = stream.write(pending)?;
        if sent == 0 {
            return Ok(());
        }
        pending = &pending[sent..];
    }
    Ok(())
}

fn allowed(request: &httparse::Request<'_, '_>, host: &str, origin: &str) -> bool {
    let mut has_host = false;
    let mut has_origin = false;
    for field in request.headers.iter() {
        if field.name.eq_ignore_ascii_case("host") {
            if has_host || field.value != host.as_bytes() {
                return false;
            }
            has_host = true;
        } else if field.name.eq_ignore_ascii_case("origin") {
            if has_origin || field.value != origin.as_bytes() {
                return false;
            }
            has_origin = true;
        } else if field.name.eq_ignore_ascii_case("content-length")
            || field.name.eq_ignore_ascii_case("transfer-encoding")
            || field.name.eq_ignore_ascii_case("upgrade")
            || field.name.eq_ignore_ascii_case("expect")
            || field.name.eq_ignore_ascii_case("sec-fetch-site") && field.value == b"cross-site"
        {
            return false;
        }
    }
    has_host
}
