//! `CACH`: the game's archive. Header, blobs, then a directory of
//! (offset, size) pairs followed by (id, name) pairs for the named entries.
use std::{collections::HashMap, ops::Range};

pub struct Archive { data: Vec<u8>, entries: Vec<Range<usize>>, pub names: HashMap<String, usize> }

impl Archive {
    pub fn parse(data: Vec<u8>) -> Result<Self, String> {
        let u = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or("truncated archive");
        if data.get(..4) != Some(b"CACH") { return Err("not a CACH archive".into()); }
        let (n, dir, len) = (u(4)?, u(8)?, u(12)?);
        if dir + len != data.len() || n * 8 > len { return Err("inconsistent archive header".into()); }
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let (a, s) = (u(dir + i * 8)?, u(dir + i * 8 + 4)?);
            if a + s > dir { return Err(format!("entry {i} is out of range")); }
            entries.push(a..a + s);
        }
        let (mut p, mut names) = (dir + n * 8, HashMap::new());
        while p < data.len() {
            let id = u(p)?;
            let end = data[p + 4..].iter().position(|&b| b == 0).ok_or("unterminated name")?;
            if id >= n { return Err("name refers to a missing entry".into()); }
            names.insert(String::from_utf8_lossy(&data[p + 4..p + 4 + end]).into_owned(), id);
            p += 5 + end;
        }
        Ok(Self { data, entries, names })
    }
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub fn get(&self, id: usize) -> Option<&[u8]> { self.entries.get(id).map(|r| &self.data[r.clone()]) }
    pub fn named(&self, name: &str) -> Result<&[u8], String> {
        self.names.get(name).and_then(|&i| self.get(i)).ok_or_else(|| format!("archive has no '{name}'"))
    }
}
