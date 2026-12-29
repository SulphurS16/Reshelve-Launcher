//! `param.sfo`, in which the PS4 says what a folder is: names and values, some of them texts.

use std::path::Path;

/// All of its texts by their names.
pub fn read(bytes: &[u8]) -> Vec<(String, String)> {
    let small = |at: usize| bytes.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])));
    let large = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let text = |b: &[u8]| String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or_default()).into_owned();
    let (Some(b"\0PSF"), Some(names), Some(values), Some(count)) = (bytes.get(..4), large(8), large(12), large(16)) else { return Vec::new() };
    let one = |i: usize| {
        let e = 20 + i * 16;
        // 0x0204 and 0x0004 are texts, 0x0404 is a number.
        if !matches!(small(e + 2)?, 0x0204 | 0x0004) {
            return None;
        }
        let (name, value, long) = (names.checked_add(small(e)?)?, values.checked_add(large(e + 12)?)?, large(e + 4)?);
        Some((text(bytes.get(name..)?), text(bytes.get(value..value.checked_add(long)?)?)))
    };
    (0..count.min(256)).filter_map(one).collect()
}

/// One of the texts a folder says of itself, from the usual places for that file.
pub fn of(folder: &Path, name: &str) -> Option<String> {
    let b = ["sce_sys/param.sfo", "param.sfo"].iter().find_map(|f| std::fs::read(folder.join(f)).ok()).filter(|b| b.len() < 1 << 20)?;
    read(&b).into_iter().find(|(k, _)| k == name).map(|(_, v)| v.trim().to_owned()).filter(|v| !v.is_empty())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn made_up(texts: &[(&str, &str)]) -> Vec<u8> {
        let (mut names, mut values, mut list) = (Vec::new(), Vec::new(), Vec::new());
        for (k, v) in texts {
            list.extend((names.len() as u16).to_le_bytes());
            list.extend(0x0204u16.to_le_bytes());
            for n in [v.len() as u32 + 1, v.len() as u32 + 1, values.len() as u32] {
                list.extend(n.to_le_bytes());
            }
            names.extend(k.bytes().chain([0]));
            values.extend(v.bytes().chain([0]));
        }
        let start = 20 + list.len();
        let mut out = b"\0PSF\x01\x01\0\0".to_vec();
        for n in [start, start + names.len(), texts.len()] {
            out.extend((n as u32).to_le_bytes());
        }
        [out, list, names, values].concat()
    }

    #[test]
    fn its_texts_are_read() {
        let b = made_up(&[("TITLE_ID", "CUSA00004"), ("SUBTITLE", "Seattle")]);
        assert_eq!(read(&b), [("TITLE_ID".into(), "CUSA00004".into()), ("SUBTITLE".into(), "Seattle".into())]);
        assert!(read(b"nothing").is_empty() && read(&b[..30]).is_empty());
    }
}
