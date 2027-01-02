//! A game's folder as one `.zar` file, which some ports play from as it is. Reads single files out of one,
//! and packs a folder into one. Written from the format's description: blocks of 64 KiB,
//! each packed with zstd or kept as it is, an index of where each block starts, the names, a tree of the
//! folders, and a footer that says where all of that is.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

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

/// Whether a copy of a game is an archive, by its name.
pub fn is_one(copy: &Path) -> bool {
    copy.extension().is_some_and(|e| e.eq_ignore_ascii_case("zar"))
}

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

    /// Where a block is in the data, and how long it is there.
    fn place(&self, i: u64) -> io::Result<(u64, usize)> {
        let entry = usize::try_from(i / BLOCKS).map_err(|_| bad("a block is out of place"))?.checked_mul(INDEX_ENTRY).ok_or_else(|| bad("a block is out of place"))?;
        let e = self.index.get(entry..entry + INDEX_ENTRY).ok_or_else(|| bad("a block isn't in its index"))?;
        let long = |k: usize| u64::from(u16::from_be_bytes([e[8 + 2 * k], e[9 + 2 * k]])) + 1;
        let k = (i % BLOCKS) as usize;
        let at = (0..k).fold(u64_at(e, 0), |a, j| a.saturating_add(long(j)));
        if at.checked_add(long(k)).is_none_or(|end| end > self.data.1) {
            return Err(bad("a block is out of place"));
        }
        Ok((at, long(k) as usize))
    }

    fn block(&mut self, i: u64) -> io::Result<Vec<u8>> {
        let (at, long) = self.place(i)?;
        let mut packed = vec![0; long];
        self.file.seek(SeekFrom::Start(self.data.0 + at))?;
        self.file.read_exact(&mut packed)?;
        if packed.len() as u64 == BLOCK {
            return Ok(packed);
        }
        let out = zstd::bulk::decompress(&packed, BLOCK as usize)?;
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

    /// Everything in it, each with its way from the top, a folder before what is in it. A name that isn't one on a
    /// disk, or leads out of the folder it is unpacked into, makes all of it unfit, as an archive may come from anywhere.
    fn all(&self) -> io::Result<Vec<(String, Node)>> {
        // No archive has more things in it than its tree has room for.
        let most = self.tree.len() / TREE_ENTRY;
        let mut all = vec![(String::new(), self.node(0).ok_or_else(|| bad("it has no first folder"))?.1)];
        let mut i = 0;
        while i < all.len() {
            if let Node::Folder { first, count } = all[i].1 {
                for n in first..first.saturating_add(count) {
                    let (name, node) = self.node(n).ok_or_else(|| bad("a folder is out of place"))?;
                    let name = std::str::from_utf8(name).ok().filter(|n| !n.contains(['/', '\\'])).ok_or_else(|| bad("a name can't be read"))?;
                    let (_, name) = crate::package::safe_name(name).map_err(|why| bad(&why))?;
                    let way = if all[i].0.is_empty() { name } else { format!("{}/{name}", all[i].0) };
                    all.push((way, node));
                    if all.len() > most {
                        return Err(bad("a folder is in itself"));
                    }
                }
            }
            i += 1;
        }
        Ok(all)
    }

    /// The bytes its files take in a folder.
    pub fn whole(&self) -> io::Result<u64> {
        let all = self.all()?;
        Ok(all.iter().fold(0, |n, (_, node)| if let Node::File { size, .. } = node { n.saturating_add(*size) } else { n }))
    }

    /// Blocks behind each other, unpacked several at once.
    fn blocks(&mut self, from: u64, count: u64) -> io::Result<Vec<u8>> {
        let places = (from..from + count).map(|i| self.place(i)).collect::<io::Result<Vec<_>>>()?;
        // Each begins where the one before it ends, so all of them can be read at once.
        if places.windows(2).any(|p| p[0].0 + p[0].1 as u64 != p[1].0) {
            return Ok((from..from + count).map(|i| self.block(i)).collect::<io::Result<Vec<_>>>()?.concat());
        }
        let (start, long) = (places.first().map_or(0, |p| p.0), places.iter().map(|p| p.1).sum());
        let mut packed = vec![0; long];
        self.file.seek(SeekFrom::Start(self.data.0 + start))?;
        self.file.read_exact(&mut packed)?;
        let mut out = vec![0; places.len() * BLOCK as usize];
        let each = places.len().div_ceil(cores()).max(1);
        let one = |(at, long): (u64, usize), out: &mut [u8]| -> io::Result<()> {
            let block = &packed[(at - start) as usize..][..long];
            if long as u64 == BLOCK {
                out.copy_from_slice(block);
            } else if zstd::bulk::decompress_to_buffer(block, out)? as u64 != BLOCK {
                return Err(bad("a block has the wrong size"));
            }
            Ok(())
        };
        std::thread::scope(|threads| {
            let parts = places.chunks(each).zip(out.chunks_mut(each * BLOCK as usize));
            let work: Vec<_> = parts.map(|(places, out)| threads.spawn(|| places.iter().zip(out.chunks_mut(BLOCK as usize)).try_for_each(|(p, out)| one(*p, out)))).collect();
            work.into_iter().try_for_each(|w| w.join().unwrap_or_else(|_| Err(io::Error::other("unpacking broke off"))))
        })?;
        Ok(out)
    }
}

/// So many of the processor's cores work on an archive. Some are left to whoever uses the PC meanwhile.
fn cores() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(2).max(1))
}

/// Puts everything in an archive into a folder again, which isn't there yet and has its name only once all of it is
/// in it. `far` hears how much is done, from 0 to 1. The archive stays as it is.
pub fn unpack(from: &Path, to: &Path, cancel: &AtomicBool, far: &dyn Fn(f32)) -> io::Result<u64> {
    if to.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let part = crate::files::beside(to, "part");
    // What an unpacking has left that was cut off. Nothing else has such a name.
    crate::swap::remove_folder(&part)?;
    let done = unpack_part(from, &part, cancel, far).and_then(|n| crate::swap::rename(&part, to).map(|()| n));
    done.inspect_err(|_| _ = crate::swap::remove_folder(&part))
}

fn unpack_part(from: &Path, to: &Path, cancel: &AtomicBool, far: &dyn Fn(f32)) -> io::Result<u64> {
    let mut archive = Archive::open(from)?;
    let (all, total) = (archive.all()?, archive.whole()?);
    let way = |name: &str| name.split('/').filter(|p| !p.is_empty()).fold(to.to_path_buf(), |p, n| p.join(n));
    let mut files = Vec::new();
    for (name, node) in &all {
        match node {
            Node::Folder { .. } => std::fs::create_dir_all(way(name))?,
            Node::File { at, size } => files.push((*at, *size, name)),
        }
    }
    // One after the other as their bytes lie in the archive, so it is read from its beginning to its end.
    files.sort_unstable();
    let blocks = files.iter().map(|(at, size, _)| at.saturating_add(*size)).max().unwrap_or(0).div_ceil(BLOCK);
    let (mut ready, mut first, mut done) = (Vec::new(), 0u64, 0u64);
    for (at, size, name) in files {
        let mut file = File::create(way(name))?;
        let (mut now, end) = (at, at.checked_add(size).ok_or_else(|| bad("a file is out of place"))?);
        while now < end {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let block = now / BLOCK;
            if !(first..first + ready.len() as u64 / BLOCK).contains(&block) {
                (ready, first) = (archive.blocks(block, (AT_ONCE as u64).min(blocks - block))?, block);
                far(done as f32 / total.max(1) as f32);
            }
            let here = (now - first * BLOCK) as usize;
            let n = (ready.len() - here).min((end - now) as usize);
            file.write_all(&ready[here..here + n])?;
            (now, done) = (now + n as u64, done + n as u64);
        }
    }
    far(1.0);
    Ok(total)
}

/// How hard the blocks are packed, as other programs for this format do.
const LEVEL: i32 = 6;
/// So many blocks are packed at once, each by one of the processor's cores.
const AT_ONCE: usize = 256;

/// Something in a folder that is packed.
struct Packed {
    name: String,
    path: PathBuf,
    /// A file's size, and where its first byte is in the data. For a folder how many things are in it, and the
    /// first of them.
    size: u64,
    at: u64,
    folder: bool,
}

/// Everything in a folder, folder by folder, so that the things in each one lie together.
fn tree_of(from: &Path) -> io::Result<Vec<Packed>> {
    let mut all = vec![Packed { name: String::new(), path: from.to_path_buf(), size: 0, at: 0, folder: true }];
    let (mut i, mut data) = (0, 0);
    while i < all.len() {
        if all[i].folder {
            let mut inside = Vec::new();
            for e in std::fs::read_dir(&all[i].path)? {
                let (e, wrong) = (e?, |what: &str, p: &Path| io::Error::new(io::ErrorKind::InvalidInput, format!("{} {what}", p.display())));
                let kind = e.file_type()?;
                if kind.is_symlink() {
                    return Err(wrong("leads somewhere else", &e.path()));
                }
                let name = e.file_name().into_string().map_err(|_| wrong("has no name that can be written down", &e.path()))?;
                inside.push(Packed { name, path: e.path(), size: if kind.is_dir() { 0 } else { e.metadata()?.len() }, at: 0, folder: kind.is_dir() });
            }
            inside.sort_by_key(|p| p.name.to_ascii_lowercase());
            (all[i].at, all[i].size) = (all.len() as u64, inside.len() as u64);
            all.extend(inside);
        } else {
            all[i].at = data;
            data += all[i].size;
        }
        i += 1;
    }
    Ok(all)
}

/// What has been written so far, with its sum.
struct Out {
    file: BufWriter<File>,
    sum: Sha256,
    at: u64,
}

impl Out {
    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.sum.update(bytes);
        self.at += bytes.len() as u64;
        self.file.write_all(bytes)
    }
}

/// Packs whole blocks, several at once, and writes them. `sizes` gets how long each one is now.
fn put_blocks(out: &mut Out, blocks: &[u8], sizes: &mut Vec<u64>) -> io::Result<()> {
    let each = blocks.len().div_ceil(BLOCK as usize).div_ceil(cores()).max(1) * BLOCK as usize;
    let pack = |part: &[u8]| -> io::Result<Vec<Vec<u8>>> {
        let mut c = zstd::bulk::Compressor::new(LEVEL)?;
        part.chunks(BLOCK as usize).map(|b| c.compress(b).map(|p| if p.len() as u64 >= BLOCK { b.to_vec() } else { p })).collect()
    };
    let done: Vec<io::Result<Vec<Vec<u8>>>> = std::thread::scope(|threads| {
        let work: Vec<_> = blocks.chunks(each).map(|part| threads.spawn(move || pack(part))).collect();
        work.into_iter().map(|w| w.join().unwrap_or_else(|_| Err(io::Error::other("packing broke off")))).collect()
    });
    for part in done {
        for b in part? {
            sizes.push(b.len() as u64);
            out.put(&b)?;
        }
    }
    Ok(())
}

/// Packs a folder into an archive, which is only there once it is whole. `far` hears how much is done, from 0
/// to 1. Gives how large it is. The folder stays as it is.
pub fn write(from: &Path, to: &Path, cancel: &AtomicBool, far: &dyn Fn(f32)) -> io::Result<u64> {
    let part = crate::files::beside(to, "part");
    let done = write_part(from, &part, cancel, far).and_then(|n| {
        // What was written has to be readable before it counts.
        Archive::open(&part)?;
        std::fs::rename(&part, to)?;
        Ok(n)
    });
    done.inspect_err(|_| _ = std::fs::remove_file(&part))
}

fn write_part(from: &Path, to: &Path, cancel: &AtomicBool, far: &dyn Fn(f32)) -> io::Result<u64> {
    let all = tree_of(from)?;
    let files = || all.iter().filter(|p| !p.folder);
    let total: u64 = files().map(|p| p.size).sum();
    let mut out = Out { file: BufWriter::with_capacity(1 << 20, File::create(to)?), sum: Sha256::new(), at: 0 };
    let (full, mut waiting, mut sizes, mut read) = (AT_ONCE * BLOCK as usize, Vec::new(), Vec::new(), 0u64);
    for p in files() {
        let (mut file, mut left) = (File::open(&p.path)?, p.size);
        while left > 0 {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = left.min((full - waiting.len()) as u64);
            if (&mut file).take(n).read_to_end(&mut waiting)? as u64 != n {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("{} is shorter than it was", p.path.display())));
            }
            (left, read) = (left - n, read + n);
            if waiting.len() == full {
                put_blocks(&mut out, &waiting, &mut sizes)?;
                waiting.clear();
                far(read as f32 / total.max(1) as f32);
            }
        }
    }
    waiting.resize(waiting.len().div_ceil(BLOCK as usize) * BLOCK as usize, 0);
    put_blocks(&mut out, &waiting, &mut sizes)?;
    let mut parts = vec![(0, out.at)];
    out.put(&vec![0; (8 - out.at % 8) as usize % 8])?;

    // Where every sixteenth block begins, and how long each one is.
    let (mut index, mut at) = (Vec::new(), 0u64);
    for group in sizes.chunks(BLOCKS as usize) {
        index.extend(at.to_be_bytes());
        for k in 0..BLOCKS as usize {
            index.extend((group.get(k).map_or(0, |n| n - 1) as u16).to_be_bytes());
        }
        at += group.iter().sum::<u64>();
    }
    let (mut names, mut known) = (Vec::new(), HashMap::new());
    let mut tree = Vec::with_capacity(all.len() * TREE_ENTRY);
    for (i, p) in all.iter().enumerate() {
        let name = match i {
            0 => 0x7fff_ffff,
            _ => *known.entry(p.name.as_str()).or_insert_with(|| {
                let (at, long) = (names.len() as u32, p.name.len());
                if long < 128 { names.push(long as u8) } else { names.extend([(long & 127) as u8 | 128, (long >> 7) as u8]) }
                names.extend(p.name.as_bytes());
                at
            }),
        };
        let words = match p.folder {
            true => [name, p.at as u32, p.size as u32, 0],
            false => [name | 1 << 31, p.at as u32, p.size as u32, (p.size >> 32 << 16) as u32 | (p.at >> 32) as u32],
        };
        tree.extend(words.iter().flat_map(|w| w.to_be_bytes()));
    }
    for part in [&index, &names, &tree, &Vec::new(), &Vec::new()] {
        parts.push((out.at, part.len() as u64));
        out.put(part)?;
    }
    let mut footer: Vec<u8> = parts.iter().flat_map(|(at, long)| [at.to_be_bytes(), long.to_be_bytes()]).flatten().collect();
    let sum = footer.len();
    footer.extend([0; 32]);
    let whole = out.at + FOOTER as u64;
    footer.extend(whole.to_be_bytes());
    footer.extend(VERSION.to_be_bytes());
    footer.extend(MAGIC.to_be_bytes());
    // The sum is that of the whole file with nothing where the sum itself stands.
    out.sum.update(&footer);
    let all = out.sum.finalize_reset();
    footer[sum..sum + 32].copy_from_slice(&all);
    out.file.write_all(&footer)?;
    out.file.into_inner().map_err(io::IntoInnerError::into_error)?.sync_all()?;
    far(1.0);
    Ok(whole)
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

    #[test]
    fn a_folder_goes_into_an_archive_and_comes_out_whole() {
        let root = std::env::temp_dir().join(format!("launcher-packing-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let mut noise = 1u64;
        let mut noisy = |n: usize| -> Vec<u8> {
            (0..n).map(|_| {
                noise = noise.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (noise >> 33) as u8
            }).collect()
        };
        let deep = format!("levels/{}/a.bin", "n".repeat(150));
        let files: Vec<(&str, Vec<u8>)> = vec![("eboot.bin", noisy(300_000)), ("Levels/b.bin", vec![7; 20_000_000]), (&deep, noisy(70_001)), ("empty.txt", Vec::new()), ("sce_sys/param.json", b"{}".to_vec()), ("sound/A.bin", noisy(65_536)), ("sound/b.bin", vec![1; 5])];
        let from = root.join("game");
        for (n, b) in &files {
            std::fs::create_dir_all(from.join(n).parent().unwrap()).unwrap();
            std::fs::write(from.join(n), b).unwrap();
        }
        let to = root.join("game.zar");
        let size = write(&from, &to, &AtomicBool::new(false), &|_| {}).unwrap();
        // What repeats itself takes next to nothing, what doesn't stays as large as it was.
        assert!(size == to.metadata().unwrap().len() && (436_000..520_000).contains(&size), "{size}");
        let mut a = Archive::open(&to).unwrap();
        for (n, b) in &files {
            assert_eq!(a.size(n), Some(b.len() as u64), "{n}");
            assert!(a.read(n, 0, usize::MAX).unwrap() == *b, "{n}");
        }
        assert!(a.is_folder("levels") && a.is_folder("sound"));
        // The sum is right.
        let mut bytes = std::fs::read(&to).unwrap();
        let at = bytes.len() - 48;
        let said: Vec<u8> = bytes[at..at + 32].to_vec();
        bytes[at..at + 32].fill(0);
        assert_eq!(Sha256::digest(&bytes)[..], said[..]);
        // A folder again, the same as it was.
        let again = root.join("again");
        assert_eq!(unpack(&to, &again, &AtomicBool::new(false), &|_| {}).unwrap(), files.iter().map(|(_, b)| b.len() as u64).sum::<u64>());
        assert!(files.iter().all(|(n, b)| std::fs::read(again.join(n)).unwrap() == *b));
        assert_eq!(unpack(&to, &again, &AtomicBool::new(false), &|_| {}).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(unpack(&to, &root.join("no"), &AtomicBool::new(true), &|_| {}).unwrap_err().kind(), io::ErrorKind::Interrupted);
        std::fs::remove_dir_all(&again).unwrap();
        // One that leads out of its folder isn't touched.
        for name in ["../out.txt", "a/../../out.txt", "C:x", "nul"] {
            std::fs::write(root.join("bad.zar"), pack(&[("fine.txt", b"x"), (name, b"y")])).unwrap();
            assert_eq!(unpack(&root.join("bad.zar"), &root.join("no"), &AtomicBool::new(false), &|_| {}).unwrap_err().kind(), io::ErrorKind::InvalidData, "{name}");
        }
        std::fs::remove_file(root.join("bad.zar")).unwrap();
        // Stopped, nothing is left.
        let other = root.join("other.zar");
        assert_eq!(write(&from, &other, &AtomicBool::new(true), &|_| {}).unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A real folder, for a port to read: `PACK=<folder> INTO=<file> cargo test real_folder -- --ignored`.
    #[test]
    #[ignore = "wants a folder of the player's"]
    fn a_real_folder_packs() {
        let path = |name: &str| PathBuf::from(std::env::var_os(name).expect("a path"));
        let begun = std::time::Instant::now();
        let size = write(&path("PACK"), &path("INTO"), &AtomicBool::new(false), &|_| {}).unwrap();
        println!("{} MB in {:.1} s", size >> 20, begun.elapsed().as_secs_f32());
    }
}
