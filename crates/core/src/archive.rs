//! Reads single files out of a `.zar` archive, the one file a player can pack a game's folder into
//! with the port's own launcher. Written from the format's description: blocks of
//! 64 KiB, each packed with zstd or kept as it is, an index of where each block starts, the names,
//! a tree of the folders, and a footer that says where all of that is.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const BLOCK: u64 = 64 * 1024;
/// One index entry says where sixteen blocks are.
const BLOCKS: u64 = 16;
const INDEX_ENTRY: usize = 8 + 2 * BLOCKS as usize;
const TREE_ENTRY: usize = 16;
const FOOTER: usize = 144;
const MAGIC: u32 = 0x169f_52d6;
const VERSION: u32 = 0x61bf_3a01;
/// More than the index, the names and the tree of any game take.
const MOST: u64 = 256 << 20;

pub struct Archive {
    file: File,
    data: (u64, u64),
    index: Vec<u8>,
    names: Vec<u8>,
    tree: Vec<u8>,
}

/// Something in the tree: a file with its place and size in the data, or a folder with its first
/// child and how many there are.
#[derive(Clone, Copy)]
enum Node {
    File { at: u64, size: u64 },
    Folder { first: u64, count: u64 },
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("the archive can't be read, {why}"))
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |b| u32::from_be_bytes(b.try_into().unwrap()))
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap()))
}

impl Archive {
    pub fn open(path: &Path) -> io::Result<Archive> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        if size <= FOOTER as u64 {
            return Err(bad("it is too short"));
        }
        let mut footer = [0u8; FOOTER];
        file.seek(SeekFrom::Start(size - FOOTER as u64))?;
        file.read_exact(&mut footer)?;
        if u32_at(&footer, 140) != MAGIC || u32_at(&footer, 136) != VERSION || u64_at(&footer, 128) != size {
            return Err(bad("it isn't a whole .zar"));
        }
        let part = |i: usize| (u64_at(&footer, i * 16), u64_at(&footer, i * 16 + 8));
        let mut read = |(at, long): (u64, u64)| -> io::Result<Vec<u8>> {
            if long > MOST || at.checked_add(long).is_none_or(|end| end > size) {
                return Err(bad("a part of it is out of place"));
            }
            let mut b = vec![0; long as usize];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut b)?;
            Ok(b)
        };
        let (index, names, tree) = (read(part(1))?, read(part(2))?, read(part(3))?);
        let data = part(0);
        if data.0.checked_add(data.1).is_none_or(|end| end > size) || tree.len() < TREE_ENTRY {
            return Err(bad("a part of it is out of place"));
        }
        Ok(Archive { file, data, index, names, tree })
    }

    fn node(&self, i: u64) -> Option<(&[u8], Node)> {
        let at = usize::try_from(i).ok()?.checked_mul(TREE_ENTRY)?;
        let e = self.tree.get(at..at + TREE_ENTRY)?;
        let (head, b, c, d) = (u32_at(e, 0), u64::from(u32_at(e, 4)), u64::from(u32_at(e, 8)), u64::from(u32_at(e, 12)));
        let node = if head >> 31 == 1 { Node::File { at: b | (d & 0xffff) << 32, size: c | (d >> 16) << 32 } } else { Node::Folder { first: b, count: c } };
        let name = usize::try_from(head & 0x7fff_ffff).ok()?;
        let name = match *self.names.get(name).unwrap_or(&0) {
            0 => &[][..],
            long if long < 128 => self.names.get(name + 1..name + 1 + usize::from(long))?,
            long => {
                let more = usize::from(*self.names.get(name + 1)?);
                let long = usize::from(long & 127) | more << 7;
                self.names.get(name + 2..name + 2 + long)?
            }
        };
        Some((name, node))
    }

    /// Finds a name such as `sce_sys/param.json`, whatever its capitals.
    fn find(&self, path: &str) -> Option<Node> {
        let mut now = self.node(0)?.1;
        for part in path.split('/').filter(|p| !p.is_empty()) {
            let Node::Folder { first, count } = now else { return None };
            now = (first..first.checked_add(count)?).map_while(|i| self.node(i)).find(|(n, _)| n.eq_ignore_ascii_case(part.as_bytes()))?.1;
        }
        Some(now)
    }

    pub fn is_file(&self, path: &str) -> bool {
        matches!(self.find(path), Some(Node::File { .. }))
    }

    pub fn is_folder(&self, path: &str) -> bool {
        matches!(self.find(path), Some(Node::Folder { .. }))
    }

    fn block(&mut self, i: u64) -> io::Result<Vec<u8>> {
        let entry = usize::try_from(i / BLOCKS).map_err(|_| bad("a block is out of place"))?.checked_mul(INDEX_ENTRY).ok_or_else(|| bad("a block is out of place"))?;
        let e = self.index.get(entry..entry + INDEX_ENTRY).ok_or_else(|| bad("a block isn't in its index"))?;
        let long = |k: usize| u64::from(u16::from_be_bytes([e[8 + 2 * k], e[9 + 2 * k]])) + 1;
        let k = (i % BLOCKS) as usize;
        let at = (0..k).fold(u64_at(e, 0), |a, j| a.saturating_add(long(j)));
        if at.checked_add(long(k)).is_none_or(|end| end > self.data.1) {
            return Err(bad("a block is out of place"));
        }
        let mut packed = vec![0; long(k) as usize];
        self.file.seek(SeekFrom::Start(self.data.0 + at))?;
        self.file.read_exact(&mut packed)?;
        if packed.len() as u64 == BLOCK {
            return Ok(packed);
        }
        let mut out = Vec::with_capacity(BLOCK as usize);
        let unpacked = ruzstd::decoding::StreamingDecoder::new(packed.as_slice()).map_err(io::Error::other)?;
        unpacked.take(BLOCK + 1).read_to_end(&mut out)?;
        if out.len() as u64 != BLOCK { Err(bad("a block has the wrong size")) } else { Ok(out) }
    }

    /// A piece of a file, shorter where the file ends.
    pub fn read(&mut self, path: &str, from: u64, long: usize) -> io::Result<Vec<u8>> {
        let Some(Node::File { at, size }) = self.find(path) else { return Err(io::ErrorKind::NotFound.into()) };
        let long = (long as u64).min(size.saturating_sub(from));
        let mut out = Vec::with_capacity(long as usize);
        let mut now = at.checked_add(from).ok_or_else(|| bad("a file is out of place"))?;
        while (out.len() as u64) < long {
            let block = self.block(now / BLOCK)?;
            let start = (now % BLOCK) as usize;
            let n = (block.len() - start).min((long - out.len() as u64) as usize);
            out.extend_from_slice(&block[start..start + n]);
            now += n as u64;
        }
        Ok(out)
    }

    pub fn size(&self, path: &str) -> Option<u64> {
        if let Some(Node::File { size, .. }) = self.find(path) { Some(size) } else { None }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Packs files the way the ports' archives are, every block kept as it is.
    pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        #[derive(Default)]
        struct Dir {
            dirs: std::collections::BTreeMap<String, Dir>,
            files: std::collections::BTreeMap<String, (u64, u64)>,
        }
        let (mut data, mut root) = (Vec::new(), Dir::default());
        for (path, bytes) in files {
            let mut parts: Vec<&str> = path.split('/').collect();
            let name = parts.pop().unwrap();
            let dir = parts.iter().fold(&mut root, |d, p| d.dirs.entry((*p).to_owned()).or_default());
            dir.files.insert(name.to_owned(), (data.len() as u64, bytes.len() as u64));
            data.extend_from_slice(bytes);
        }
        data.resize(data.len().div_ceil(BLOCK as usize) * BLOCK as usize, 0);
        let blocks = data.len() as u64 / BLOCK;
        let mut index = Vec::new();
        for i in 0..blocks.div_ceil(BLOCKS) {
            index.extend((i * BLOCKS * BLOCK).to_be_bytes());
            index.extend([0xff; 2 * BLOCKS as usize]);
        }
        let mut names = Vec::new();
        let mut name = |n: &str| {
            let at = names.len() as u32;
            if n.len() < 128 { names.push(n.len() as u8) } else { names.extend([(n.len() & 127) as u8 | 128, (n.len() >> 7) as u8]) }
            names.extend(n.as_bytes());
            at
        };
        // Folder by folder, so the children of each lie together.
        let mut tree: Vec<[u32; 4]> = vec![[0x7fff_ffff, 0, 0, 0]];
        let mut open = std::collections::VecDeque::from([(0usize, root)]);
        while let Some((i, d)) = open.pop_front() {
            (tree[i][1], tree[i][2]) = (tree.len() as u32, (d.dirs.len() + d.files.len()) as u32);
            for (n, (at, size)) in d.files {
                tree.push([name(&n) | 1 << 31, at as u32, size as u32, (size >> 32 << 16) as u32 | (at >> 32) as u32]);
            }
            for (n, d) in d.dirs {
                tree.push([name(&n), 0, 0, 0]);
                open.push_back((tree.len() - 1, d));
            }
        }
        let tree: Vec<u8> = tree.iter().flatten().flat_map(|w| w.to_be_bytes()).collect();
        let (mut out, mut footer) = (Vec::new(), Vec::new());
        for part in [&data, &index, &names, &tree, &Vec::new(), &Vec::new()] {
            footer.extend((out.len() as u64).to_be_bytes());
            footer.extend((part.len() as u64).to_be_bytes());
            out.extend(part);
        }
        footer.extend([0; 32]);
        footer.extend(((out.len() + FOOTER) as u64).to_be_bytes());
        footer.extend(VERSION.to_be_bytes());
        footer.extend(MAGIC.to_be_bytes());
        out.extend(footer);
        out
    }

    #[test]
    fn files_come_out_as_they_went_in() {
        let big: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let long = format!("data/{}/x.bin", "n".repeat(200));
        let zar = pack(&[("sce_sys/param.json", b"{}"), ("big.bin", &big), (&long, b"deep")]);
        let path = std::env::temp_dir().join(format!("launcher-archive-{}.zar", std::process::id()));
        std::fs::write(&path, &zar).unwrap();
        let mut a = Archive::open(&path).unwrap();
        assert_eq!(a.read("SCE_SYS/Param.json", 0, 100).unwrap(), b"{}");
        assert_eq!(a.read("big.bin", 0, usize::MAX).unwrap(), big);
        assert_eq!(a.read("big.bin", 65_000, 2000).unwrap(), big[65_000..67_000]);
        assert_eq!(a.read(&long, 1, 2).unwrap(), b"ee");
        assert!(a.is_folder("sce_sys") && !a.is_file("sce_sys") && a.is_file("big.bin") && !a.is_folder("nothing"));
        assert_eq!(a.size("big.bin"), Some(200_000));
        assert!(a.read("nothing", 0, 1).is_err());
        std::fs::write(&path, &zar[..zar.len() - 10]).unwrap();
        assert!(Archive::open(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
