//! Private lab. A user-supplied address can only appear inside a synthetic
//! packet. The OS destinations are always the sockets just bound here.
use super::{Blocked, Hold, Observation, Result, ReviewRequired, FAILED, MAX_BYTES, USAGE};
use std::io::{self, IsTerminal, Read};
use std::net::{Ipv4Addr, UdpSocket};
use std::thread;
use std::time::Duration;

struct Pair {
    a: UdpSocket,
    b: UdpSocket,
    a_port: u16,
    b_port: u16,
}

impl Pair {
    fn open() -> io::Result<Self> {
        let a = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let b = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
        let local = a.local_addr()?;
        let remote = b.local_addr()?;
        a.connect(remote)?;
        b.connect(local)?;
        for socket in [&a, &b] {
            socket.set_read_timeout(Some(Duration::from_secs(1)))?;
            socket.set_write_timeout(Some(Duration::from_secs(1)))?;
        }
        Ok(Self {
            a,
            b,
            a_port: local.port(),
            b_port: remote.port(),
        })
    }

    // Exact wire image checks include dialog IDs, SDP ports and RTP headers.
    fn deliver(&self, bytes: &[u8], reverse: bool) -> Result<()> {
        let (source, target) = if reverse {
            (&self.b, &self.a)
        } else {
            (&self.a, &self.b)
        };
        let mut received = [0; 2048];
        if source.send(bytes).map_err(|_| FAILED)? != bytes.len() {
            return Err(FAILED);
        }
        let n = target.recv(&mut received).map_err(|_| FAILED)?;
        if &received[..n] != bytes {
            return Err(FAILED);
        }
        Ok(())
    }
}

fn datagram(dst: Ipv4Addr, tunnel: bool) -> Vec<u8> {
    // IPv4, UDP, fixed payload. Zero UDP checksum is permitted over IPv4.
    let payload = b"FoxForge local lab";
    let length = (28 + payload.len()) as u16;
    let mut ip = [0_u8; 20];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&length.to_be_bytes());
    ip[8] = 1;
    ip[9] = 17;
    ip[12..16].copy_from_slice(&[10, 0, 0, 1]);
    ip[16..20].copy_from_slice(&dst.octets());
    let mut sum: u32 = ip
        .chunks_exact(2)
        .map(|p| u32::from(u16::from_be_bytes([p[0], p[1]])))
        .sum();
    while sum > 65535 {
        sum = (sum >> 16) + (sum & 65535);
    }
    ip[10..12].copy_from_slice(&(!(sum as u16)).to_be_bytes());
    let mut packet = Vec::new();
    if tunnel {
        // VXLAN valid VNI flag, VNI 7, and a synthetic Ethernet II header.
        packet.extend([8, 0, 0, 0, 0, 0, 7, 0]);
        packet.extend([2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0]);
    }
    packet.extend(ip);
    packet.extend([0xc0, 0, 0xc0, 1]);
    packet.extend((length - 20).to_be_bytes());
    packet.extend([0, 0]);
    packet.extend(payload);
    packet
}

pub fn route(destination: &str) -> Observation {
    let ip = destination.parse::<Ipv4Addr>().map_err(|_| USAGE)?;
    if !ip.is_private() || io::stdin().is_terminal() {
        return Err(USAGE);
    }
    let mut text = String::new();
    io::stdin()
        .take((MAX_BYTES + 1) as u64)
        .read_to_string(&mut text)
        .map_err(|_| FAILED)?;
    let mut lines = text.lines();
    if text.len() > MAX_BYTES || lines.next() != Some("prefix\tmetric\tpath\tstate") {
        return Err(FAILED);
    }
    let mut candidates = Vec::new();
    let mut rows = 0;
    for line in lines {
        rows += 1;
        let fields: Vec<_> = line.split('\t').collect();
        let [cidr, cost, path, state] = fields.as_slice() else {
            return Err(FAILED);
        };
        let (base, width) = cidr.split_once('/').ok_or(FAILED)?;
        let base = base.parse::<Ipv4Addr>().map_err(|_| FAILED)?;
        let bits = width.parse::<u8>().map_err(|_| FAILED)?;
        let metric = cost.parse::<u16>().map_err(|_| FAILED)?;
        if rows > 512
            || !(1..=32).contains(&bits)
            || bits.to_string() != width
            || metric.to_string() != *cost
            || !matches!(*path, "direct" | "vxlan" | "deny")
            || !matches!(*state, "up" | "down" | "pending")
        {
            return Err(FAILED);
        }
        let mask = u32::MAX << (32 - bits);
        let start = u32::from(base);
        if start & !mask != 0 || !base.is_private() || !Ipv4Addr::from(start | !mask).is_private() {
            return Err(FAILED);
        }
        if u32::from(ip) & mask == start {
            candidates.push((32 - bits, metric, *path, *state));
        }
    }
    if rows == 0 {
        return Err(FAILED);
    }
    // Resolve specificity first. Never fall through an unavailable or
    // ambiguous preferred route to a less specific path.
    candidates.sort_unstable();
    let Some(&(inverse, metric, path, state)) = candidates.first() else {
        return Ok((Blocked, r#""matched":false,"delivered":false"#.into()));
    };
    let tied = candidates
        .iter()
        .take_while(|row| (row.0, row.1) == (inverse, metric))
        .count();
    let bits = 32 - inverse;
    let decision = if candidates[..tied]
        .iter()
        .any(|row| row.2 == "deny" || row.3 == "down")
    {
        Blocked
    } else if tied > 1 || state == "pending" {
        Hold
    } else {
        let packet = datagram(ip, path == "vxlan");
        Pair::open().map_err(|_| FAILED)?.deliver(&packet, false)?;
        ReviewRequired
    };
    let delivered = decision == ReviewRequired;
    let vxlan = delivered && path == "vxlan";
    let metrics = format!(
        r#""matched":true,"prefix_bits":{bits},"metric":{metric},"equal_cost":{tied},"delivered":{delivered},"vxlan":{vxlan}"#
    );
    Ok((decision, metrics))
}

fn sdp(port: u16) -> String {
    format!(
        "v=0\r\no=- {port} 1 IN IP4 127.0.0.1\r\ns=Lab\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=audio {port} RTP/AVP 0\r\na=rtpmap:0 PCMU/8000\r\na=sendrecv\r\n"
    )
}

fn signal(pair: &Pair, method: &str, response: &str, body: &str, rejected: bool) -> Result<()> {
    let a = pair.a_port;
    let b = pair.b_port;
    let reverse = !response.is_empty();
    let request = if reverse {
        format!("SIP/2.0 {response}")
    } else {
        format!("{method} sip:b@127.0.0.1:{b} SIP/2.0")
    };
    let tag = if method == "INVITE" && !reverse {
        ""
    } else {
        ";tag=local-b"
    };
    let branch = if rejected { "INVITE" } else { method };
    let seq = if method == "BYE" { 2 } else { 1 };
    let mut wire = format!(
        "{request}\r\nVia: SIP/2.0/UDP 127.0.0.1:{a};branch=z9hG4bK-{a}-{branch}\r\nFrom: <sip:a@127.0.0.1:{a}>;tag=local-a\r\nTo: <sip:b@127.0.0.1:{b}>{tag}\r\nCall-ID: {a}-{b}@127.0.0.1\r\nCSeq: {seq} {method}\r\n"
    );
    if !reverse {
        wire.push_str("Max-Forwards: 1\r\n");
    }
    if !body.is_empty() {
        let contact = if reverse { "b" } else { "a" };
        let port = if reverse { b } else { a };
        wire.push_str(&format!("Contact: <sip:{contact}@127.0.0.1:{port}>\r\n"));
        wire.push_str("Content-Type: application/sdp\r\n");
    }
    wire.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    pair.deliver(wire.as_bytes(), reverse)
}

fn rtp(pair: &Pair, index: u16, reverse: bool) -> Result<()> {
    // Five 20 ms G.711 mu-law silence packets per direction. Deterministic
    // fixtures for this closed pair, never interoperated with a live trunk.
    let mut packet = [0xff; 172];
    packet[0] = 0x80;
    packet[1] = if index == 0 { 0x80 } else { 0 };
    packet[2..4].copy_from_slice(&(100 + index).to_be_bytes());
    packet[4..8].copy_from_slice(&(u32::from(index) * 160).to_be_bytes());
    packet[8..12].copy_from_slice(&(1 + u32::from(reverse)).to_be_bytes());
    pair.deliver(&packet, reverse)
}

pub fn call(fault: &str) -> Observation {
    let sip = Pair::open().map_err(|_| FAILED)?;
    let audio = Pair::open().map_err(|_| FAILED)?;
    signal(&sip, "INVITE", "", &sdp(audio.a_port), false)?;
    if fault == "busy" {
        signal(&sip, "INVITE", "486 Busy Here", "", true)?;
        signal(&sip, "ACK", "", "", true)?;
        return Ok((Blocked, r#""response":486,"established":false"#.into()));
    }
    signal(&sip, "INVITE", "200 OK", &sdp(audio.b_port), false)?;
    if fault == "missing-ack" {
        return Ok((Hold, r#""response":200,"established":false"#.into()));
    }
    signal(&sip, "ACK", "", "", false)?;
    let mut inbound = 0;
    for index in 0..5 {
        if index > 0 {
            thread::sleep(Duration::from_millis(20));
        }
        rtp(&audio, index, false)?;
        if fault != "one-way" {
            rtp(&audio, index, true)?;
            inbound += 1;
        }
    }
    signal(&sip, "BYE", "", "", false)?;
    signal(&sip, "BYE", "200 OK", "", false)?;
    let decision = if inbound == 5 {
        ReviewRequired
    } else {
        Blocked
    };
    let metrics = format!(
        r#""response":200,"established":true,"outbound_rtp":5,"inbound_rtp":{inbound},"terminated":true"#
    );
    Ok((decision, metrics))
}
