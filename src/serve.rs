//! Serve the bundled viewer once. No filesystem routes or evidence requests.
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::thread::sleep;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);
const REQUEST: Duration = Duration::from_secs(2);
const FAILED: &str = "local viewer unavailable";

pub fn run(args: &[String]) -> Result<(String, u8), &'static str> {
    if !args.is_empty() {
        return Err("usage: foxforge serve");
    }
    let page = super::workspace::run(&[])?.0;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| FAILED)?;
    listener.set_nonblocking(true).map_err(|_| FAILED)?;
    let host = listener.local_addr().map_err(|_| FAILED)?.to_string();
    {
        let mut out = io::stdout().lock();
        writeln!(out, "http://{host}/").map_err(|_| FAILED)?;
        out.flush().map_err(|_| FAILED)?;
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut attempts = 0;
    while Instant::now() < deadline && attempts < 16 {
        match listener.accept() {
            Ok((mut stream, addr)) => {
                attempts += 1;
                if addr.ip().is_loopback() && visit(&mut stream, &host, &page, deadline).is_ok() {
                    return Ok(("Workspace served. Listener closed.".to_owned(), 0));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => sleep(Duration::from_millis(20)),
            Err(_) => return Err(FAILED),
        }
    }
    Err("local viewer expired without a visit")
}

fn visit(stream: &mut TcpStream, host: &str, page: &str, deadline: Instant) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(REQUEST))?;
    let until = deadline.min(Instant::now() + REQUEST);
    let mut buffer = [0; 8192];
    let mut used = 0;
    while used < buffer.len() {
        stream.set_read_timeout(Some(until.saturating_duration_since(Instant::now())))?;
        let count = stream.read(&mut buffer[used..])?;
        if count == 0 {
            break;
        }
        let start = used.saturating_sub(3);
        used += count;
        if buffer[start..used].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    if !std::str::from_utf8(&buffer[..used]).is_ok_and(|s| valid(s, host)) {
        let error = b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
        stream.write_all(error)?;
        return Err(io::ErrorKind::InvalidData.into());
    }
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Content-Security-Policy: frame-ancestors 'none'\r\nX-Frame-Options: DENY\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        page.len()
    )?;
    stream.write_all(page.as_bytes())
}

fn valid(request: &str, host: &str) -> bool {
    let Some(headers) = request.strip_suffix("\r\n\r\n") else {
        return false;
    };
    let mut lines = headers.split("\r\n");
    if lines.next() != Some("GET / HTTP/1.1") {
        return false;
    }
    let mut found = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return false;
        };
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !value.bytes().all(|b| matches!(b, b'\t' | 32..=126))
        {
            return false;
        }
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" if !found && value == host => found = true,
            "host" | "content-length" | "transfer-encoding" | "upgrade" | "expect" | "origin"
            | "purpose" | "sec-purpose" => return false,
            "sec-fetch-site" if !matches!(value, "none" | "same-origin") => return false,
            "sec-fetch-dest" if value != "document" => return false,
            _ => {}
        }
    }
    found
}
