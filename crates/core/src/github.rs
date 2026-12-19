//! The latest release of each port, asked for sparingly: GitHub's last answer is kept, and asking
//! again about something unchanged costs GitHub nothing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::catalog::Port;
use crate::net::{Net, refused};
use crate::trouble::Trouble;
use crate::version::{Version, fill, from_pattern};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
    /// GitHub's own check of the file, as `sha256:...`.
    #[serde(default)]
    pub digest: Option<String>,
}

/// GitHub's answer, in its own words. Only what is used.
mod said {
    #[derive(serde::Deserialize)]
    pub struct Asset {
        pub name: String,
        pub size: u64,
        pub browser_download_url: String,
        #[serde(default)]
        pub digest: Option<String>,
    }

    #[derive(serde::Deserialize)]
    pub struct Release {
        pub tag_name: String,
        #[serde(default)]
        pub body: Option<String>,
        #[serde(default)]
        pub draft: bool,
        #[serde(default)]
        pub prerelease: bool,
        #[serde(default)]
        pub published_at: Option<String>,
        pub assets: Vec<Asset>,
    }
}

impl From<said::Release> for Answer {
    fn from(r: said::Release) -> Answer {
        let assets = r.assets.into_iter().map(|a| Asset { name: a.name, size: a.size, url: a.browser_download_url, digest: a.digest }).collect();
        Answer { tag: r.tag_name, body: r.body, draft: r.draft, prerelease: r.prerelease, published_at: r.published_at, assets }
    }
}

/// A release as the launcher remembers it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    pub tag: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub etag: Option<String>,
    /// When GitHub was last asked, in seconds since 1970.
    pub asked: i64,
    pub answer: Option<Answer>,
}

/// GitHub's last answers, by repository.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    pub repositories: BTreeMap<String, Kept>,
}

/// A release the launcher can install.
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub version: Version,
    pub zip: Asset,
    pub signature: Option<Asset>,
    /// What changed, as the release says it.
    pub changes: String,
    pub published: Option<String>,
}

/// Asks GitHub for a repository's latest release. Nothing there yet is an answer too.
pub fn ask(net: &Net, repository: &str, kept: &Kept) -> Result<Kept, Trouble> {
    let mut headers = vec![("accept", "application/vnd.github+json"), ("x-github-api-version", "2022-11-28")];
    if let Some(e) = &kept.etag {
        headers.push(("if-none-match", e));
    }
    let (mut answer, _) = net.get(&net.api(&format!("/repos/{repository}/releases/latest")), &headers)?;
    let now = jiff::Timestamp::now().as_second();
    match answer.status().as_u16() {
        200 => {
            let etag = answer.headers().get("etag").and_then(|v| v.to_str().ok()).map(str::to_owned);
            let text = answer.body_mut().with_config().limit(4 << 20).read_to_string().map_err(|e| {
                log::warn!("GitHub's answer broke off: {e}");
                Trouble::Offline
            })?;
            let found: Answer = serde_json::from_str::<said::Release>(&text)
                .map_err(|e| {
                    log::warn!("GitHub's answer makes no sense: {e}");
                    Trouble::Offline
                })?
                .into();
            log::info!("{repository} is at {}", found.tag);
            Ok(Kept { etag, asked: now, answer: Some(found) })
        }
        304 => Ok(Kept { asked: now, ..kept.clone() }),
        404 => {
            log::info!("{repository} has no release");
            Ok(Kept { etag: None, asked: now, answer: None })
        }
        _ => Err(refused(&answer)),
    }
}

/// The release in an answer, if it has the shape the port's entry asks for.
pub fn usable(port: &Port, kept: &Kept) -> Option<Remote> {
    let (release, answer) = (port.here()?, kept.answer.as_ref()?);
    if answer.draft || answer.prerelease {
        return None;
    }
    let version = from_pattern(&release.tag, &answer.tag, true)?;
    let asset = |pattern: &str| {
        let name = fill(pattern, &version);
        answer.assets.iter().find(|a| a.name == name).cloned()
    };
    let zip = asset(&release.zip).filter(|z| z.size > 0)?;
    let signature = match &release.signature {
        // A port that signs its releases is never taken without the signature.
        Some(s) => Some(asset(s)?),
        None => None,
    };
    Some(Remote { zip, signature, changes: changes(answer.body.as_deref().unwrap_or("")), published: answer.published_at.clone(), version })
}

/// The part of a release's words that says what changed.
fn changes(body: &str) -> String {
    let lines: Vec<&str> = body.lines().map(str::trim_end).collect();
    let is_head = |l: &str| l.starts_with("## ") || l.starts_with("# ");
    let start = lines.iter().position(|l| is_head(l) && l.trim_start_matches('#').trim().eq_ignore_ascii_case("changes"));
    let Some(start) = start else { return body.trim().to_owned() };
    let end = lines[start + 1..].iter().position(|l| is_head(l)).map_or(lines.len(), |n| start + 1 + n);
    lines[start + 1..end].join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(tag: &str, names: &[&str]) -> Kept {
        let assets = names.iter().map(|n| Asset { name: (*n).into(), size: 10, url: format!("https://github.com/x/{n}"), digest: None }).collect();
        Kept { answer: Some(Answer { tag: tag.into(), body: None, draft: false, prerelease: false, published_at: None, assets }), ..Kept::default() }
    }

    #[test]
    fn a_release_is_used_only_when_it_is_whole() {
        let ports = crate::catalog::load();
        let p = ports.iter().find(|p| p.id == "regaliant").unwrap();
        if p.here().is_none() {
            return;
        }
        let both = ["Regaliant-0.2.4.zip", "Regaliant-0.2.4.zip.sig"];
        assert_eq!(usable(p, &kept("v0.2.4", &both)).unwrap().version.to_string(), "0.2.4");
        assert!(usable(p, &kept("v0.2.4", &both[..1])).is_none(), "the signature is missing");
        assert!(usable(p, &kept("v0.2.5", &both)).is_none(), "the files are of another version");
        assert!(usable(p, &kept("0.2.4", &both)).is_none());
        assert!(usable(p, &kept("v0.2.4-beta", &both)).is_none());
        assert!(usable(p, &Kept::default()).is_none());
    }

    #[test]
    fn the_changes_are_found_in_the_words() {
        assert_eq!(changes("Hello\r\n\r\n## Changes\r\nSince 1:\r\n\r\n- a\r\n- b\r\n\r\n## Requirements\r\n- c"), "Since 1:\n\n- a\n- b");
        assert_eq!(changes("- only this"), "- only this");
    }
}
