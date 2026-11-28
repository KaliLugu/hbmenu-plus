//! Protocole 3dslink (port des parties réseau de `netloader.c` / `netsender.c`),
//! générique sur `Read`/`Write` pour être testable sans socket.

use std::io::{self, Read, Write};

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

pub const PORT: u16 = 17491;
pub const CHUNK: usize = 16 * 1024;
pub const PING: &[u8] = b"3dsboot";
pub const PONG: &[u8] = b"boot3ds";

/// Erreur réseau avec le nom de l'étape, affichée comme `[étape:code]`.
#[derive(Debug)]
pub struct NetError {
    pub step: &'static str,
    pub code: i32,
}

impl NetError {
    pub fn new(step: &'static str, code: i32) -> Self {
        Self { step, code }
    }
    pub fn io(step: &'static str, e: &io::Error) -> Self {
        Self {
            step,
            code: e.raw_os_error().unwrap_or(0),
        }
    }
}

pub type NetResult<T> = Result<T, NetError>;

pub fn read_u32(r: &mut impl Read, step: &'static str) -> NetResult<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).map_err(|e| NetError::io(step, &e))?;
    Ok(u32::from_le_bytes(b))
}

pub fn write_u32(w: &mut impl Write, v: u32, step: &'static str) -> NetResult<()> {
    w.write_all(&v.to_le_bytes())
        .map_err(|e| NetError::io(step, &e))
}

/// Nom de fichier reçu : refuse les chemins qui sortent de `sdmc:/3ds/`.
pub fn sanitize_name(name: &str) -> Option<&str> {
    let ok = !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains(':')
        && name
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..");
    ok.then_some(name)
}

/// Reçoit des blocs `u32 taille + données zlib` et écrit le flux décompressé.
/// `progress` reçoit le total décompressé.
pub fn receive_and_decompress(
    r: &mut impl Read,
    w: &mut impl Write,
    mut progress: impl FnMut(usize),
) -> NetResult<()> {
    let mut d = Decompress::new(true);
    let mut inbuf = vec![0u8; CHUNK];
    let mut out = vec![0u8; CHUNK];
    let mut total = 0usize;
    loop {
        let size = read_u32(r, "chunksize")? as usize;
        if size == 0 || size > CHUNK {
            return Err(NetError::new("chunksize", size as i32));
        }
        r.read_exact(&mut inbuf[..size])
            .map_err(|_| NetError::new("closed", 0))?;

        let mut consumed = 0;
        loop {
            let (in0, out0) = (d.total_in(), d.total_out());
            let st = d
                .decompress(&inbuf[consumed..size], &mut out, FlushDecompress::None)
                .map_err(|_| NetError::new("inflate", -3))?;
            consumed += (d.total_in() - in0) as usize;
            let have = (d.total_out() - out0) as usize;
            w.write_all(&out[..have])
                .map_err(|_| NetError::new("fwrite", 0))?;
            total += have;
            progress(total);
            if st == Status::StreamEnd {
                return w.flush().map_err(|_| NetError::new("fwrite", 0));
            }
            if have < out.len() {
                break;
            }
        }
    }
}

/// Compresse `r` et l'envoie en blocs `u32 taille + données`.
/// `progress` reçoit le nombre d'octets source lus.
pub fn compress_and_send(
    r: &mut impl Read,
    w: &mut impl Write,
    mut progress: impl FnMut(usize),
) -> NetResult<()> {
    let mut c = Compress::new(Compression::default(), true);
    let mut inbuf = vec![0u8; CHUNK];
    let mut out = vec![0u8; CHUNK];
    let mut read_total = 0usize;
    loop {
        let mut n = 0;
        while n < CHUNK {
            match r.read(&mut inbuf[n..]) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return Err(NetError::new("ferror", 0)),
            }
        }
        read_total += n;
        progress(read_total);
        let flush = if n < CHUNK {
            FlushCompress::Finish
        } else {
            FlushCompress::None
        };
        let mut consumed = 0;
        loop {
            let (in0, out0) = (c.total_in(), c.total_out());
            let st = c
                .compress(&inbuf[consumed..n], &mut out, flush)
                .map_err(|_| NetError::new("deflate", 0))?;
            consumed += (c.total_in() - in0) as usize;
            let have = (c.total_out() - out0) as usize;
            if have != 0 {
                write_u32(w, have as u32, "chunk size")?;
                w.write_all(&out[..have])
                    .map_err(|e| NetError::io("have", &e))?;
            }
            let done = match flush {
                FlushCompress::Finish => st == Status::StreamEnd,
                _ => have < out.len() && consumed == n,
            };
            if done {
                break;
            }
        }
        if n < CHUNK {
            return Ok(());
        }
    }
}

/// Adresse IPv4 saisie au clavier (`192.168.001.010` accepté, en décimal).
/// Refuse `0.0.0.0`, comme l'original.
pub fn parse_ip(text: &str) -> Option<std::net::Ipv4Addr> {
    let text = text.trim_end_matches('\0').trim();
    if text.len() < 7 {
        return None;
    }
    let mut octets = [0u8; 4];
    let mut parts = text.split('.');
    for o in &mut octets {
        let p = parts.next()?;
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *o = p.parse::<u16>().ok().filter(|&v| v <= 255)? as u8;
    }
    if parts.next().is_some() || octets == [0; 4] {
        return None;
    }
    Some(octets.into())
}

/// Argument ajouté pour que l'appli sache d'où vient le transfert
/// (`%08x_3DSLINK_`, adresse en ordre réseau lue comme un `u32` little-endian).
pub fn netlinked_arg(remote: std::net::Ipv4Addr) -> String {
    format!("{:08x}_3DSLINK_", u32::from_le_bytes(remote.octets()))
}

/// Ligne de commande envoyée après le fichier par le netsender.
pub fn sender_cmdline(name: &str) -> Vec<u8> {
    let mut cmd = format!("3dslink:/{name}").into_bytes();
    cmd.push(0);
    let mut out = (cmd.len() as u32).to_le_bytes().to_vec();
    out.extend(cmd);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn roundtrip() {
        let data: Vec<u8> = (0..100_000u32)
            .flat_map(|i| (i % 251).to_le_bytes())
            .collect();
        let mut wire = Vec::new();
        let mut sent = 0;
        compress_and_send(&mut Cursor::new(&data), &mut wire, |n| sent = n).unwrap();
        assert_eq!(sent, data.len());

        let mut out = Vec::new();
        let mut got = 0;
        receive_and_decompress(&mut Cursor::new(&wire), &mut out, |n| got = n).unwrap();
        assert_eq!(out, data);
        assert_eq!(got, data.len());
    }

    #[test]
    fn exact_multiple_of_chunk() {
        let data = vec![7u8; CHUNK * 2];
        let mut wire = Vec::new();
        compress_and_send(&mut Cursor::new(&data), &mut wire, |_| {}).unwrap();
        let mut out = Vec::new();
        receive_and_decompress(&mut Cursor::new(&wire), &mut out, |_| {}).unwrap();
        assert_eq!(out, data);
    }

    #[test]
    fn rejects_oversized_chunk_and_eof() {
        let mut wire = ((CHUNK + 1) as u32).to_le_bytes().to_vec();
        wire.extend(vec![0; CHUNK + 1]);
        let e =
            receive_and_decompress(&mut Cursor::new(&wire), &mut Vec::new(), |_| {}).unwrap_err();
        assert_eq!(e.step, "chunksize");
        let e = receive_and_decompress(&mut Cursor::new(&[] as &[u8]), &mut Vec::new(), |_| {})
            .unwrap_err();
        assert_eq!(e.step, "chunksize");
    }

    #[test]
    fn names_and_args() {
        assert_eq!(sanitize_name("app.3dsx"), Some("app.3dsx"));
        assert_eq!(sanitize_name("sub/app.3dsx"), Some("sub/app.3dsx"));
        assert_eq!(sanitize_name("../boot.3dsx"), None);
        assert_eq!(sanitize_name("/boot.3dsx"), None);
        assert_eq!(
            netlinked_arg("192.168.1.2".parse().unwrap()),
            "0201a8c0_3DSLINK_"
        );
        assert_eq!(&sender_cmdline("a.3dsx")[..4], &16u32.to_le_bytes());
        assert_eq!(
            parse_ip("192.168.001.010"),
            Some("192.168.1.10".parse().unwrap())
        );
        assert_eq!(parse_ip("000.000.000.000"), None);
        assert_eq!(parse_ip("256.1.1.1"), None);
        assert_eq!(parse_ip("1.2.3"), None);
    }
}
