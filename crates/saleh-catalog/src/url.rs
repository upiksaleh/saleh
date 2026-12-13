//! HTTPS links and media host rules.

use std::fmt;

/// An absolute HTTPS URL without credentials, port other than 443, or fragment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpsUrl {
    value: String,
    host: String,
}

impl HttpsUrl {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        if value.len() > 4096 {
            return Err("URL is longer than 4096 bytes");
        }
        let rest = value
            .strip_prefix("https://")
            .ok_or("URL must use https://")?;
        if value
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '#'))
        {
            return Err("URL contains spaces, controls, backslashes or a fragment");
        }
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let authority = &rest[..end];
        if authority.contains('@') {
            return Err("URL must not contain credentials");
        }
        let host = authority.strip_suffix(":443").unwrap_or(authority);
        if !valid_host(host) {
            return Err("URL host is not a valid domain name");
        }
        Ok(Self {
            value: value.to_owned(),
            host: host.to_ascii_lowercase(),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.value
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// Resolve a relative path against this URL's directory.
    pub fn join(&self, path: &str) -> Result<Self, &'static str> {
        if !relative_path(path) {
            return Err("path must be relative and must not contain ..");
        }
        let base = self.value.split('?').next().unwrap_or(&self.value);
        let directory = &base[..=base.rfind('/').unwrap_or(base.len() - 1)];
        let directory = if directory.len() <= "https://".len() {
            format!("{base}/")
        } else {
            directory.to_owned()
        };
        Self::parse(&format!("{directory}{path}"))
    }
}

impl fmt::Display for HttpsUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.value)
    }
}

pub(crate) fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// A path below a catalog directory: no scheme, no leading slash, no `..`.
pub(crate) fn relative_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.starts_with('/')
        && !path.contains("://")
        && !path.contains(['\\', '#', '?', '%'])
        && !path.chars().any(|c| c.is_whitespace() || c.is_control())
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Whether `host` is one of `allowed` or a subdomain of one.
pub fn host_allowed(host: &str, allowed: &[String]) -> bool {
    let host = host.to_ascii_lowercase();
    allowed.iter().any(|domain| {
        let domain = domain.to_ascii_lowercase();
        host == domain
            || host
                .strip_suffix(domain.as_str())
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

/// Expand `gh:owner/repo[@ref][/path]` into the raw GitHub URL followed by a
/// jsDelivr mirror. `path` defaults to `catalog.json`; a path that does not end
/// in `.json` is a directory holding `catalog.json`. Returns `None` when
/// `value` does not start with `gh:`.
pub fn github(value: &str) -> Option<Result<Vec<HttpsUrl>, &'static str>> {
    let spec = value.strip_prefix("gh:")?;
    Some(github_urls(spec))
}

fn github_urls(spec: &str) -> Result<Vec<HttpsUrl>, &'static str> {
    const USAGE: &str = "use gh:owner/repo, gh:owner/repo@ref or gh:owner/repo@ref/path";
    let mut parts = spec.splitn(3, '/');
    let owner = parts.next().unwrap_or_default();
    let repo_ref = parts.next().ok_or(USAGE)?;
    let path = parts.next().filter(|p| !p.is_empty());
    let (repo, reference) = match repo_ref.split_once('@') {
        Some((repo, reference)) => (repo, Some(reference)),
        None => (repo_ref, None),
    };
    let name = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !name(owner) || !name(repo) || reference.is_some_and(|r| !name(r)) {
        return Err(USAGE);
    }
    let path = match path {
        None => "catalog.json".to_owned(),
        Some(p) if p.ends_with(".json") => p.to_owned(),
        Some(p) => format!("{}/catalog.json", p.trim_end_matches('/')),
    };
    if !relative_path(&path) {
        return Err("the path after the repository must be relative and must not contain ..");
    }
    let raw = format!(
        "https://raw.githubusercontent.com/{owner}/{repo}/{}/{path}",
        reference.unwrap_or("HEAD")
    );
    let mirror = match reference {
        Some(r) => format!("https://cdn.jsdelivr.net/gh/{owner}/{repo}@{r}/{path}"),
        None => format!("https://cdn.jsdelivr.net/gh/{owner}/{repo}/{path}"),
    };
    Ok(vec![HttpsUrl::parse(&raw)?, HttpsUrl::parse(&mirror)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_https_links() {
        let url = HttpsUrl::parse("https://Server8.MP3Quran.net:443/afs/001.mp3").unwrap();
        assert_eq!(url.host(), "server8.mp3quran.net");
    }

    #[test]
    fn rejects_other_schemes_credentials_and_fragments() {
        for bad in [
            "http://mp3quran.net/a.mp3",
            "file:///etc/passwd",
            "https://user:pw@mp3quran.net/a.mp3",
            "https://mp3quran.net:8443/a.mp3",
            "https://mp3quran.net/a.mp3#t=10",
            "https://mp3quran.net/a b.mp3",
            "https://localhost/a.mp3",
            "https://-bad.net/a",
        ] {
            assert!(HttpsUrl::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn matches_media_hosts_by_domain_and_subdomain() {
        let hosts = vec!["mp3quran.net".to_owned()];
        assert!(host_allowed("mp3quran.net", &hosts));
        assert!(host_allowed("server8.mp3quran.net", &hosts));
        assert!(!host_allowed("evilmp3quran.net", &hosts));
        assert!(!host_allowed("mp3quran.net.evil.org", &hosts));
    }

    #[test]
    fn expands_github_shorthand() {
        let urls = |s| {
            github(s)
                .unwrap()
                .unwrap()
                .into_iter()
                .map(|u| u.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            urls("gh:upiksaleh/saleh-catalog"),
            [
                "https://raw.githubusercontent.com/upiksaleh/saleh-catalog/HEAD/catalog.json",
                "https://cdn.jsdelivr.net/gh/upiksaleh/saleh-catalog/catalog.json",
            ]
        );
        assert_eq!(
            urls("gh:a/b@v2/sub/dir"),
            [
                "https://raw.githubusercontent.com/a/b/v2/sub/dir/catalog.json",
                "https://cdn.jsdelivr.net/gh/a/b@v2/sub/dir/catalog.json",
            ]
        );
        assert_eq!(
            urls("gh:a/b@main/x.json")[0],
            "https://raw.githubusercontent.com/a/b/main/x.json"
        );
        for bad in [
            "gh:a",
            "gh:a/",
            "gh:a/b@",
            "gh:a/b/../x.json",
            "gh:a b/c",
            "gh:../b",
        ] {
            assert!(github(bad).unwrap().is_err(), "{bad}");
        }
        assert!(github("https://example.org/catalog.json").is_none());
    }

    #[test]
    fn joins_relative_shard_paths() {
        let root = HttpsUrl::parse("https://example.org/cat/catalog.json").unwrap();
        assert_eq!(
            root.join("mp3quran/id.json").unwrap().as_str(),
            "https://example.org/cat/mp3quran/id.json"
        );
        assert!(root.join("../secret.json").is_err());
        assert!(root.join("/abs.json").is_err());
        assert!(root.join("https://evil.org/x.json").is_err());
    }
}
