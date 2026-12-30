//! The network: GitHub and nothing else. Every address, also one GitHub sends the launcher on to, is
//! checked against the few places release files come from.

use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::{Agent, Body};

use crate::trouble::Trouble;

const API: &str = "https://api.github.com";
const LONGEST_WAY: usize = 5;

pub struct Net {
    agent: Agent,
    api: String,
    /// A test run's own server on this PC, the only other place allowed.
    test: Option<String>,
}

impl Net {
    pub fn new() -> Net {
        Net::with(API.to_owned(), None)
    }

    /// A test run: `base` is a server on this PC standing in for GitHub.
    pub fn test(base: &str) -> Option<Net> {
        let base = base.trim_end_matches('/');
        base.starts_with("http://127.0.0.1:").then(|| Net::with(base.to_owned(), Some(format!("{base}/"))))
    }

    fn with(api: String, test: Option<String>) -> Net {
        let config = Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .user_agent(crate::branding::user_agent())
            .http_status_as_error(false)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build();
        Net { agent: config.into(), api, test }
    }

    pub fn api(&self, path: &str) -> String {
        format!("{}{path}", self.api)
    }

    /// Where a file of another repository on GitHub is. A test run's server has them too.
    pub fn place(&self, url: &str) -> String {
        match &self.test {
            Some(t) => url.replacen("https://raw.githubusercontent.com/", t, 1).replacen("https://api.github.com/", t, 1),
            None => url.to_owned(),
        }
    }

    fn allowed(&self, url: &str) -> bool {
        if let Some(t) = &self.test {
            return url.starts_with(t.as_str());
        }
        let Some(host) = url.strip_prefix("https://").map(|r| r.split(['/', '?', '#']).next().unwrap_or("")) else { return false };
        ["api.github.com", "github.com"].contains(&host) || (host.ends_with(".githubusercontent.com") && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'))
    }

    /// Asks for an address and follows it on. Answers with where it ended, for asking again there.
    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<(Response<Body>, String), Trouble> {
        let mut at = url.to_owned();
        for _ in 0..LONGEST_WAY {
            if !self.allowed(&at) {
                log::error!("not a place release files come from: {}", at.split('?').next().unwrap_or(""));
                return Err(Trouble::NoRelease);
            }
            let mut ask = self.agent.get(&at);
            for (k, v) in headers {
                ask = ask.header(*k, *v);
            }
            let answer = ask.call().map_err(|e| {
                log::warn!("no answer from GitHub: {e}");
                Trouble::Offline
            })?;
            let code = answer.status().as_u16();
            if !matches!(code, 301 | 302 | 303 | 307 | 308) {
                return Ok((answer, at));
            }
            match answer.headers().get("location").and_then(|l| l.to_str().ok()) {
                Some(l) => at = l.to_owned(),
                None => return Err(Trouble::Offline),
            }
        }
        log::error!("sent on too many times");
        Err(Trouble::Offline)
    }
}

impl Default for Net {
    fn default() -> Net {
        Net::new()
    }
}

/// What GitHub's answer code means when it isn't the hoped-for one.
pub fn refused(answer: &Response<Body>) -> Trouble {
    let code = answer.status().as_u16();
    let head = |k: &str| answer.headers().get(k).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<i64>().ok());
    log::warn!("GitHub answered {code}");
    match code {
        403 | 429 => Trouble::Busy(head("x-ratelimit-reset").or_else(|| Some(jiff::Timestamp::now().as_second() + head("retry-after")?))),
        404 | 410 => Trouble::NoRelease,
        _ => Trouble::Offline,
    }
}

/// A file on GitHub read in pieces where they are needed, such as a zip's list of contents.
pub struct Remotely<'a> {
    net: &'a Net,
    url: String,
    len: u64,
    at: u64,
    piece: (u64, Vec<u8>),
}

const PIECE: u64 = 128 << 10;

impl<'a> Remotely<'a> {
    pub fn new(net: &'a Net, url: &str, len: u64) -> Remotely<'a> {
        Remotely { net, url: url.to_owned(), len, at: 0, piece: (0, Vec::new()) }
    }

    fn fetch(&mut self, at: u64) -> std::io::Result<()> {
        let from = at.min(self.len.saturating_sub(PIECE));
        let to = (from + PIECE).min(self.len);
        let (mut answer, ended) = self.net.get(&self.url, &[("range", &format!("bytes={from}-{}", to - 1))]).map_err(std::io::Error::other)?;
        self.url = ended;
        if answer.status().as_u16() != 206 {
            return Err(std::io::Error::other("no pieces to be had"));
        }
        let bytes = answer.body_mut().with_config().limit(PIECE + 1).read_to_vec().map_err(std::io::Error::other)?;
        if bytes.len() as u64 != to - from {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.piece = (from, bytes);
        Ok(())
    }
}

impl Read for Remotely<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.len || out.is_empty() {
            return Ok(0);
        }
        let (from, bytes) = &self.piece;
        if self.at < *from || self.at >= from + bytes.len() as u64 {
            self.fetch(self.at)?;
        }
        let (from, bytes) = &self.piece;
        let have = &bytes[(self.at - from) as usize..];
        let n = have.len().min(out.len());
        out[..n].copy_from_slice(&have[..n]);
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Remotely<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_is_asked() {
        let n = Net::new();
        for good in ["https://api.github.com/repos/a/b", "https://github.com/a/b/releases/download/v1/x.zip", "https://release-assets.githubusercontent.com/x?sig=1"] {
            assert!(n.allowed(good), "{good}");
        }
        for bad in [
            "http://github.com/a",
            "https://github.com.evil.example/a",
            "https://evil.example/github.com",
            "https://githubusercontent.com.evil.example/",
            "https://evil@github.com/",
            "https://evil.example?.githubusercontent.com",
            "https://x:y@a.githubusercontent.com/",
            "file:///C:/Windows",
            "http://127.0.0.1:80/",
        ] {
            assert!(!n.allowed(bad), "{bad}");
        }
        assert!(Net::test("http://10.0.0.1:80").is_none() && Net::test("https://evil.example").is_none());
        let t = Net::test("http://127.0.0.1:8123/").unwrap();
        assert!(t.allowed("http://127.0.0.1:8123/x") && !t.allowed("https://github.com/") && !t.allowed("http://127.0.0.1:81234/"));
    }
}
