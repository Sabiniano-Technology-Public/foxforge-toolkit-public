//! One deterministic SQLite 3 snapshot. See https://sqlite.org/fileformat2.html.
//! The fixed schema and 4,096-row cap need at most one level of table branches.
use super::{ResultOf, Row};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Seek, SeekFrom, Write};

const SIZE: usize = 4096;
const LIMIT: &str = "SQLite snapshot exceeds format bounds";
const TABLE: &str = "CREATE TABLE observations (
 site TEXT NOT NULL, epoch INTEGER NOT NULL, source TEXT NOT NULL, decision TEXT NOT NULL,
 samples INTEGER NOT NULL, incomplete INTEGER NOT NULL, violations INTEGER NOT NULL,
 peak_delay_ms REAL, peak_jitter_ms REAL, peak_loss_percent REAL,
 inbound TEXT NOT NULL, outbound TEXT NOT NULL)";

enum Value<'a> {
    Text(&'a str),
    Int(u64),
    Real(Option<f64>),
}

// Only the row ID, payload length and serial types use varints here.
fn varint(bytes: &mut Vec<u8>, n: usize) -> ResultOf<()> {
    if n >= 16384 {
        return Err(LIMIT);
    }
    if n >= 128 {
        bytes.push(0x80 | (n >> 7) as u8);
    }
    bytes.push((n & 127) as u8);
    Ok(())
}

fn cell(id: usize, values: &[Value<'_>]) -> ResultOf<Vec<u8>> {
    let mut header = vec![0];
    let mut data = Vec::new();
    for v in values {
        match v {
            Value::Text(s) => {
                varint(&mut header, 13 + 2 * s.len())?;
                data.extend_from_slice(s.as_bytes());
            }
            Value::Int(n) => {
                header.push(6);
                data.extend_from_slice(&n.to_be_bytes());
            }
            Value::Real(Some(x)) => {
                header.push(7);
                data.extend_from_slice(&x.to_be_bytes());
            }
            Value::Real(None) => header.push(0),
        }
    }
    // No overflow pages or multi-byte header lengths in this snapshot.
    let size = header.len() + data.len();
    if header.len() > 127 || size > SIZE - 35 {
        return Err(LIMIT);
    }
    header[0] = header.len() as u8;
    let mut out = Vec::new();
    varint(&mut out, size)?;
    varint(&mut out, id)?;
    out.extend(header);
    out.extend(data);
    Ok(out)
}

struct Page {
    bytes: [u8; SIZE],
    base: usize,
    count: u16,
    end: usize,
}

impl Page {
    fn new(base: usize, leaf: bool) -> Self {
        let mut bytes = [0; SIZE];
        bytes[base] = if leaf { 13 } else { 5 };
        Self {
            bytes,
            base,
            count: 0,
            end: SIZE,
        }
    }

    fn insert(&mut self, data: &[u8]) -> ResultOf<()> {
        // Pointers grow forward in row-ID order. Cells pack from the page end.
        let header = if self.bytes[self.base] == 13 { 8 } else { 12 };
        let offset = self.base + header + usize::from(self.count) * 2;
        if offset + 2 + data.len() > self.end {
            return Err(LIMIT);
        }
        self.end -= data.len();
        self.count += 1;
        let pointer = (self.end as u16).to_be_bytes();
        self.bytes[self.end..self.end + data.len()].copy_from_slice(data);
        self.bytes[offset..offset + 2].copy_from_slice(&pointer);
        let h = &mut self.bytes[self.base..];
        h[3..5].copy_from_slice(&self.count.to_be_bytes());
        h[5..7].copy_from_slice(&pointer);
        Ok(())
    }
}

fn schema() -> ResultOf<Page> {
    use Value::{Int, Text};
    let mut page = Page::new(100, true);
    let name = "observations";
    let table = [Text("table"), Text(name), Text(name), Int(2), Text(TABLE)];
    page.insert(&cell(1, &table)?)?;
    // Share the two static view definitions with the SQL script export.
    for (id, name) in [(2, "review_queue"), (3, "voice_trend")] {
        let sql = include_str!("history.sql");
        let start = sql.find(&format!("CREATE VIEW {name} AS")).ok_or(LIMIT)?;
        let (view, _) = sql[start..].split_once(';').ok_or(LIMIT)?;
        let values = [Text("view"), Text(name), Text(name), Int(0), Text(view)];
        page.insert(&cell(id, &values)?)?;
    }
    let h = &mut page.bytes;
    h[..16].copy_from_slice(b"SQLite format 3\0");
    h[16..18].copy_from_slice(&(SIZE as u16).to_be_bytes());
    h[18..24].copy_from_slice(&[1, 1, 0, 64, 32, 32]);
    // Change counter, schema cookie, UTF-8, user version and version-valid-for.
    for offset in [24, 40, 56, 60, 92] {
        h[offset..offset + 4].copy_from_slice(&1_u32.to_be_bytes());
    }
    h[44..48].copy_from_slice(&4_u32.to_be_bytes());
    Ok(page)
}

fn snapshot(rows: &[Row<'_>]) -> ResultOf<Vec<u8>> {
    use Value::{Int, Real, Text};
    let mut bytes = schema()?.bytes.to_vec();
    bytes.resize(2 * SIZE, 0);
    let mut root = Page::new(0, false);
    let mut leaf = Page::new(0, true);
    for (i, row) in rows.iter().enumerate() {
        let obs = &row.observation;
        let [inbound, outbound] = obs.directions();
        let values = [
            Text(row.site),
            Int(row.time),
            Text(obs.source),
            Text(obs.decision().name()),
            Int(obs.samples.into()),
            Int(obs.incomplete.into()),
            Int(obs.violations.into()),
            Real(obs.maxima[0]),
            Real(obs.maxima[1]),
            Real(obs.maxima[2]),
            Text(inbound),
            Text(outbound),
        ];
        let entry = cell(i + 1, &values)?;
        if leaf.insert(&entry).is_err() {
            bytes.extend_from_slice(&leaf.bytes);
            let child = (bytes.len() / SIZE) as u32;
            let mut separator = child.to_be_bytes().to_vec();
            varint(&mut separator, i)?; // Largest row ID in this child.
            root.insert(&separator)?;
            leaf = Page::new(0, true);
            leaf.insert(&entry)?;
        }
    }
    if root.count == 0 {
        root = leaf;
    } else {
        bytes.extend_from_slice(&leaf.bytes);
        let last = (bytes.len() / SIZE) as u32;
        root.bytes[8..12].copy_from_slice(&last.to_be_bytes());
    }
    bytes[SIZE..2 * SIZE].copy_from_slice(&root.bytes);
    let pages = (bytes.len() / SIZE) as u32;
    bytes[28..32].copy_from_slice(&pages.to_be_bytes());
    Ok(bytes)
}

pub(super) fn save(rows: &[Row<'_>], path: &str) -> ResultOf<String> {
    let bytes = snapshot(rows)?;
    let create_error = "use a new SQLite path without existing sidecar files";
    for suffix in ["-journal", "-wal", "-shm"] {
        match fs::symlink_metadata(format!("{path}{suffix}")) {
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            _ => return Err(create_error),
        }
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| create_error)?;
    // An interrupted body write must not leave a recognizable SQLite header.
    file.seek(SeekFrom::Start(16))
        .and_then(|_| file.write_all(&bytes[16..]))
        .and_then(|_| file.sync_all())
        .and_then(|_| file.rewind())
        .and_then(|_| file.write_all(&bytes[..16]))
        .and_then(|_| file.sync_all())
        .map_err(|_| "SQLite write failed, discard the new file")?;
    Ok(format!(
        r#"{{"schema":"foxforge.sqlite.v1","rows":{},"bytes":{},"authorized":false}}"#,
        rows.len(),
        bytes.len()
    ))
}
