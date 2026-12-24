use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAX_MOOV: u64 = 64 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Trim {
    pub start: u64,
    pub frames: Option<u64>,
}

fn be32(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from(u32::from_be_bytes(
        b.get(at..at + 4)?.try_into().ok()?,
    )))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

fn child<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    children(data).find(|(n, _)| n == name).map(|(_, b)| b)
}

fn children(data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let size = be32(data, at)? as usize;
        let name: [u8; 4] = data.get(at + 4..at + 8)?.try_into().ok()?;
        let (head, size) = match size {
            0 => (8, data.len() - at),
            1 => (16, usize::try_from(be64(data, at + 8)?).ok()?),
            n => (8, n),
        };
        let end = at.checked_add(size)?;
        let body = data.get(at + head..end)?;
        at = end;
        Some((name, body))
    })
}

fn read_moov(path: &Path) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut head = [0u8; 16];
        f.read_exact(&mut head[..8]).ok()?;
        let (skip, size) = match be32(&head, 0)? {
            0 => (8, len - at),
            1 => {
                f.read_exact(&mut head[8..]).ok()?;
                (16, be64(&head, 8)?)
            }
            n => (8, n),
        };
        if size < skip || at.checked_add(size)? > len {
            return None;
        }
        if &head[4..8] == b"moov" {
            if size > MAX_MOOV {
                return None;
            }
            let mut body = vec![0; (size - skip) as usize];
            f.read_exact(&mut body).ok()?;
            return Some(body);
        }
        at += size;
    }
    None
}

fn itunes(moov: &[u8]) -> Option<Trim> {
    let at = moov.windows(8).position(|w| w == b"iTunSMPB")?;
    let text: String = moov[at + 8..moov.len().min(at + 220)]
        .iter()
        .map(|b| {
            if b.is_ascii_hexdigit() {
                *b as char
            } else {
                ' '
            }
        })
        .collect();
    let fields: Vec<u64> = text
        .split_whitespace()
        .filter(|w| w.len() == 8 || w.len() == 16)
        .filter_map(|w| u64::from_str_radix(w, 16).ok())
        .collect();
    let (start, frames) = (*fields.get(1)?, *fields.get(3)?);
    (start < 48_000 && frames > 0).then_some(Trim {
        start,
        frames: Some(frames),
    })
}

fn movie_scale(moov: &[u8]) -> Option<u64> {
    let mvhd = child(moov, b"mvhd")?;
    be32(mvhd, if mvhd.first() == Some(&1) { 20 } else { 12 })
}

fn edit_list(moov: &[u8], rate: u32) -> Option<Trim> {
    let movie = movie_scale(moov).unwrap_or(0);
    for (name, trak) in children(moov) {
        if &name != b"trak" {
            continue;
        }
        let mdia = child(trak, b"mdia")?;
        if child(mdia, b"hdlr").and_then(|h| h.get(8..12)) != Some(b"soun") {
            continue;
        }
        let mdhd = child(mdia, b"mdhd")?;
        let (scale, duration) = if mdhd.first() == Some(&1) {
            (be32(mdhd, 20)?, be64(mdhd, 24)?)
        } else {
            (be32(mdhd, 12)?, be32(mdhd, 16)?)
        };
        let elst = child(child(trak, b"edts")?, b"elst")?;
        let wide = elst.first() == Some(&1);
        let step = if wide { 20 } else { 12 };
        for i in 0..be32(elst, 4)? as usize {
            let at = 8 + i * step;
            let (length, media, empty) = if wide {
                (be64(elst, at)?, be64(elst, at + 8)?, u64::MAX)
            } else {
                (be32(elst, at)?, be32(elst, at + 4)?, u64::from(u32::MAX))
            };
            if media == empty {
                continue;
            }
            let to_frames = |v: u64, scale: u64| v.checked_mul(u64::from(rate))?.checked_div(scale);
            let whole = duration
                .checked_sub(media)
                .and_then(|v| to_frames(v, scale))
                .filter(|f| *f > 0);
            let edited = to_frames(length, movie).filter(|f| *f > 0);
            return Some(Trim {
                start: to_frames(media, scale)?,
                frames: match (whole, edited) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                },
            });
        }
    }
    None
}

pub fn trim(path: &Path, rate: u32) -> Trim {
    let Some(moov) = read_moov(path) else {
        return Trim::default();
    };
    itunes(&moov)
        .or_else(|| edit_list(&moov, rate))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_itunes_gapless_tag() {
        let mut moov = b"xxxxiTunSMPB\0\0\0\x84data\0\0\0\x01\0\0\0\0".to_vec();
        moov.extend_from_slice(b" 00000000 00000840 000001CA 00000000003F31F6 00000000");
        assert_eq!(
            itunes(&moov),
            Some(Trim {
                start: 0x840,
                frames: Some(0x3F31F6)
            })
        );
    }

    #[test]
    fn broken_atoms_do_not_panic() {
        for data in [
            &b""[..],
            b"\0\0\0\x01moov",
            b"\xff\xff\xff\xfftrak",
            b"\0\0\0\0trak",
        ] {
            assert_eq!(edit_list(data, 44_100), None);
            assert_eq!(itunes(data), None);
        }
    }
}
