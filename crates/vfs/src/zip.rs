use crate::{normalize, VfsError};
use lzma_rust2::LzmaReader;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

pub struct ZipEntry {
    pub method: u16,
    pub csize: u32,
    pub size: u32,
    pub local: u32,
}

pub struct Zip {
    map: memmap2::Mmap,
    base: usize,
    len: usize,
    pub entries: HashMap<String, ZipEntry>,
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

impl Zip {
    pub fn open_region(path: &Path, base: u64, len: u64) -> Result<Self, VfsError> {
        let f = std::fs::File::open(path)?;
        let map = unsafe { memmap2::Mmap::map(&f)? };
        let base = base as usize;
        let len = len as usize;
        if base.checked_add(len).map(|e| e > map.len()).unwrap_or(true) {
            return Err(VfsError::Corrupt("zip region out of bounds"));
        }
        let mut z = Zip { map, base, len, entries: HashMap::new() };
        z.index()?;
        Ok(z)
    }

    fn data(&self) -> &[u8] {
        &self.map[self.base..self.base + self.len]
    }

    fn index(&mut self) -> Result<(), VfsError> {
        let d = self.data();
        if d.len() < 22 {
            return Ok(());
        }
        let lo = d.len().saturating_sub(65557);
        let mut eocd = None;
        let mut i = d.len() - 22;
        loop {
            if u32_at(d, i) == Some(0x0605_4b50) {
                eocd = Some(i);
                break;
            }
            if i == lo {
                break;
            }
            i -= 1;
        }
        let Some(e) = eocd else { return Err(VfsError::Corrupt("zip eocd")) };
        let count = u16_at(d, e + 10).unwrap_or(0) as usize;
        let mut o = u32_at(d, e + 16).unwrap_or(0) as usize;
        let mut entries = HashMap::with_capacity(count);
        for _ in 0..count {
            if u32_at(d, o) != Some(0x0201_4b50) {
                break;
            }
            let method = u16_at(d, o + 10).unwrap_or(0);
            let csize = u32_at(d, o + 20).unwrap_or(0);
            let size = u32_at(d, o + 24).unwrap_or(0);
            let nlen = u16_at(d, o + 28).unwrap_or(0) as usize;
            let xlen = u16_at(d, o + 30).unwrap_or(0) as usize;
            let clen = u16_at(d, o + 32).unwrap_or(0) as usize;
            let local = u32_at(d, o + 42).unwrap_or(0);
            let Some(name) = d.get(o + 46..o + 46 + nlen) else { break };
            let name = normalize(&String::from_utf8_lossy(name));
            if !name.is_empty() {
                entries.insert(name, ZipEntry { method, csize, size, local });
            }
            o += 46 + nlen + xlen + clen;
        }
        self.entries = entries;
        Ok(())
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let e = self.entries.get(path)?;
        let d = self.data();
        let lo = e.local as usize;
        if u32_at(d, lo)? != 0x0403_4b50 {
            return None;
        }
        let nlen = u16_at(d, lo + 26)? as usize;
        let xlen = u16_at(d, lo + 28)? as usize;
        let start = lo + 30 + nlen + xlen;
        let raw = d.get(start..start + e.csize as usize)?;
        match e.method {
            0 => Some(raw.to_vec()),
            14 => {
                let psize = u16_at(raw, 2)? as usize;
                let props = raw.get(4..4 + psize)?;
                if props.len() < 5 {
                    return None;
                }
                let mut out = Vec::with_capacity(e.size.min(1 << 26) as usize);
                let mut r = LzmaReader::new_with_props(raw.get(4 + psize..)?, e.size as u64, props[0], u32_at(props, 1)?, None).ok()?;
                r.read_to_end(&mut out).ok()?;
                Some(out)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_packed_with_lzma_unpacks() {
        // A zip of one file, "lemni " twenty times, as bspzip writes it: version, size of the properties, properties, data.
        let raw = [&[9, 20, 5, 0][..], &[93, 0, 0, 1, 0], &[0, 54, 25, 73, 254, 195, 205, 20, 174, 116, 246, 30, 83, 255, 255, 195, 250, 0, 0]].concat();
        let (raw_len, len) = ((raw.len() as u32).to_le_bytes(), 120u32.to_le_bytes());
        let sizes = [&[0; 4][..], &raw_len, &len, &[5, 0, 0, 0]].concat();
        let local = [&b"PK\x03\x04"[..], &[63, 0, 0, 0, 14, 0, 0, 0, 0, 0], &sizes, b"a.txt", &raw].concat();
        let central = [&b"PK\x01\x02"[..], &[63, 0, 63, 0, 0, 0, 14, 0, 0, 0, 0, 0], &sizes, &[0; 14], b"a.txt"].concat();
        let end = [&b"PK\x05\x06"[..], &[0, 0, 0, 0, 1, 0, 1, 0], &(central.len() as u32).to_le_bytes(), &(local.len() as u32).to_le_bytes(), &[0, 0]].concat();
        let file = std::env::temp_dir().join(format!("lemni_zip_test_{}", std::process::id()));
        let zip = [local, central, end].concat();
        std::fs::write(&file, &zip).unwrap();
        let read = Zip::open_region(&file, 0, zip.len() as u64).unwrap().read("a.txt");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(read.unwrap(), b"lemni ".repeat(20));
    }
}
