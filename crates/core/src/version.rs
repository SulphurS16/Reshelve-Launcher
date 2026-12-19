//! Version numbers such as `0.2.3`, compared number by number.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Version(Vec<u32>);

impl FromStr for Version {
    type Err = ();

    fn from_str(text: &str) -> Result<Version, ()> {
        let parts: Result<Vec<u32>, _> = text.split('.').map(str::parse).collect();
        match parts {
            Ok(p) if (1..=5).contains(&p.len()) && text.split('.').all(|x| x.bytes().all(|b| b.is_ascii_digit())) => Ok(Version(p)),
            _ => Err(()),
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        let n = self.0.len().max(other.0.len());
        let at = |v: &Version, i: usize| v.0.get(i).copied().unwrap_or(0);
        (0..n).map(|i| at(self, i).cmp(&at(other, i))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

impl serde::Serialize for Version {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for Version {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Version, D::Error> {
        let text = String::deserialize(d)?;
        text.parse().map_err(|_| serde::de::Error::custom(format!("{text:?} is not a version")))
    }
}

/// Reads the version out of a text that follows a pattern such as `v{version}`. `whole` asks for
/// nothing to come after the pattern.
pub fn from_pattern(pattern: &str, text: &str, whole: bool) -> Option<Version> {
    let (before, after) = pattern.split_once("{version}")?;
    let rest = text.strip_prefix(before)?;
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    let number = rest[..end].trim_end_matches('.');
    let tail = &rest[number.len()..];
    let fits = if whole { tail == after } else { tail.starts_with(after) };
    fits.then(|| number.parse().ok()).flatten()
}

/// The text a pattern gives for a version.
pub fn fill(pattern: &str, version: &Version) -> String {
    pattern.replace("{version}", &version.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        let v = |t: &str| t.parse::<Version>().unwrap();
        assert!(v("0.2.10") > v("0.2.9"));
        assert!(v("1.0") > v("0.99.99"));
        assert_eq!(v("1.0").cmp(&v("1.0.0")), Ordering::Equal);
        for bad in ["", "1.", ".1", "1..2", "1.x", "+1.2", "1.2-beta", "1.2.3.4.5.6"] {
            assert!(bad.parse::<Version>().is_err(), "{bad}");
        }
    }

    #[test]
    fn versions_are_read_out_of_patterns() {
        let v = |t: &str| Some(t.parse::<Version>().unwrap());
        assert_eq!(from_pattern("v{version}", "v0.2.3", true), v("0.2.3"));
        assert_eq!(from_pattern("v{version}", "v0.2.3-beta", true), None);
        assert_eq!(from_pattern("Regaliant-{version}.zip", "Regaliant-0.2.3.zip", true), v("0.2.3"));
        assert_eq!(from_pattern("Regaliant {version}", "Regaliant 0.2.3 - an unofficial PC port", false), v("0.2.3"));
        assert_eq!(from_pattern("Regaliant {version}", "Somewhat Regaliant 0.2.3", false), None);
        assert_eq!(fill("Regaliant-{version}.zip.sig", &v("0.2.3").unwrap()), "Regaliant-0.2.3.zip.sig");
    }
}
