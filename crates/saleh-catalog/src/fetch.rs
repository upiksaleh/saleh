//! Download catalogs over HTTPS (feature `fetch`).
//!
//! Requests are only made to `https://` URLs, bodies are limited to
//! [`MAX_FILE_BYTES`], the root is requested with `If-None-Match`, and
//! mirrors are tried only when a location cannot be reached. A location that
//! answers with a catalog that fails verification is an error, not a reason
//! to try a mirror.

use std::time::Duration;

use ureq::Agent;

use crate::error::{Error, Result};
use crate::load::{Loaded, load_with};
use crate::parse::MAX_FILE_BYTES;
use crate::url::{HttpsUrl, relative_path};
use crate::verify::Expect;

/// The answer to one request.
#[derive(Debug)]
pub enum Fetched {
    Body {
        bytes: Vec<u8>,
        etag: Option<String>,
    },
    NotModified,
    Missing,
}

/// Makes the HTTP requests for catalogs, or none at all in offline mode.
#[derive(Clone)]
pub struct Fetcher {
    agent: Option<Agent>,
    loopback: bool,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher {
    pub fn new() -> Self {
        Self::with_agent(
            Agent::config_builder()
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_global(Some(Duration::from_secs(60)))
                .user_agent(concat!("saleh-catalog/", env!("CARGO_PKG_VERSION")))
                .build()
                .into(),
        )
    }

    /// Use a caller-configured agent. It must not follow redirects or treat
    /// HTTP statuses as errors, so this fetcher can check each hop.
    pub fn with_agent(agent: Agent) -> Self {
        Self {
            agent: Some(agent),
            loopback: false,
        }
    }

    /// A fetcher that refuses every request.
    pub fn offline() -> Self {
        Self {
            agent: None,
            loopback: false,
        }
    }

    pub fn is_offline(&self) -> bool {
        self.agent.is_none()
    }

    /// Also allow `http://127.0.0.1:PORT/` URLs. For tests with a local server.
    #[doc(hidden)]
    pub fn allow_loopback_http(mut self) -> Self {
        self.loopback = true;
        self
    }

    fn check(&self, url: &str) -> Result<()> {
        let loopback = self.loopback && url.starts_with("http://127.0.0.1:");
        if loopback || HttpsUrl::parse(url).is_ok() {
            Ok(())
        } else {
            Err(Error::Network {
                url: url.to_owned(),
                message: "only https:// URLs are allowed".into(),
            })
        }
    }

    /// GET `url`, sending `etag` as `If-None-Match`. Follows up to five
    /// redirects to other allowed URLs.
    pub fn get(&self, url: &str, etag: Option<&str>) -> Result<Fetched> {
        let agent = self.agent.as_ref().ok_or(Error::Offline)?;
        let mut url = url.to_owned();
        for _ in 0..6 {
            self.check(&url)?;
            let mut request = agent.get(&url).header("Accept", "application/json");
            if let Some(etag) = etag {
                request = request.header("If-None-Match", etag);
            }
            let mut response = request.call().map_err(|e| Error::Network {
                url: url.clone(),
                message: e.to_string(),
            })?;
            let status = response.status().as_u16();
            match status {
                200 => {
                    let etag = response
                        .headers()
                        .get("etag")
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_owned);
                    let bytes = response
                        .body_mut()
                        .with_config()
                        .limit(MAX_FILE_BYTES)
                        .read_to_vec()
                        .map_err(|e| match e {
                            ureq::Error::BodyExceedsLimit(_) => Error::TooLarge {
                                what: url.clone(),
                                limit: MAX_FILE_BYTES,
                            },
                            other => Error::Network {
                                url: url.clone(),
                                message: other.to_string(),
                            },
                        })?;
                    return Ok(Fetched::Body { bytes, etag });
                }
                304 => return Ok(Fetched::NotModified),
                404 | 410 => return Ok(Fetched::Missing),
                301 | 302 | 303 | 307 | 308 => {
                    let location = response
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(|| Error::Http {
                            url: url.clone(),
                            status,
                        })?;
                    url = redirect_target(&url, location);
                }
                _ => return Err(Error::Http { url, status }),
            }
        }
        Err(Error::Network {
            url,
            message: "too many redirects".into(),
        })
    }
}

fn redirect_target(from: &str, location: &str) -> String {
    if location.starts_with('/') && !location.starts_with("//") {
        let scheme_end = from.find("://").map_or(0, |i| i + 3);
        let origin_end = from[scheme_end..]
            .find('/')
            .map_or(from.len(), |i| scheme_end + i);
        format!("{}{location}", &from[..origin_end])
    } else {
        location.to_owned()
    }
}

fn sibling(url: &str, path: &str) -> Result<String> {
    if !relative_path(path) {
        return Err(Error::Network {
            url: url.to_owned(),
            message: format!("shard path {path} is not relative"),
        });
    }
    let base = url.split('?').next().unwrap_or(url);
    let directory = &base[..=base.rfind('/').unwrap_or(base.len() - 1)];
    Ok(format!("{directory}{path}"))
}

/// The result of refreshing one catalog.
#[derive(Debug)]
pub enum Refresh {
    /// The location that issued `etag` answered 304.
    NotModified { url: String },
    /// A new verified copy from `url`.
    Updated {
        url: String,
        etag: Option<String>,
        loaded: Box<Loaded>,
    },
}

/// Download and verify a catalog from the first location that can be reached.
///
/// `etag` is `(url, etag)` from the last download and is only sent back to
/// that URL.
pub fn refresh(
    fetcher: &Fetcher,
    locations: &[String],
    etag: Option<(&str, &str)>,
    expect: &Expect<'_>,
) -> Result<Refresh> {
    if fetcher.is_offline() {
        return Err(Error::Offline);
    }
    let mut last_error = None;
    for url in locations {
        let tag = etag.filter(|(u, _)| u == url).map(|(_, t)| t);
        match from_location(fetcher, url, tag, expect) {
            Err(e @ (Error::Network { .. } | Error::Http { .. } | Error::NotFound { .. })) => {
                last_error = Some(e);
            }
            other => return other,
        }
    }
    Err(last_error.unwrap_or(Error::NotFound {
        url: "(no catalog location)".into(),
    }))
}

fn from_location(
    fetcher: &Fetcher,
    url: &str,
    etag: Option<&str>,
    expect: &Expect<'_>,
) -> Result<Refresh> {
    let (root, new_etag) = match fetcher.get(url, etag)? {
        Fetched::Body { bytes, etag } => (bytes, etag),
        Fetched::NotModified => {
            return Ok(Refresh::NotModified {
                url: url.to_owned(),
            });
        }
        Fetched::Missing => {
            return Err(Error::NotFound {
                url: url.to_owned(),
            });
        }
    };
    let signature_url = format!("{}.minisig", url.split('?').next().unwrap_or(url));
    let signature = match fetcher.get(&signature_url, None)? {
        Fetched::Body { bytes, .. } => Some(
            String::from_utf8(bytes)
                .map_err(|_| Error::Signature(format!("{signature_url} is not text")))?,
        ),
        Fetched::Missing => None,
        Fetched::NotModified => {
            return Err(Error::Http {
                url: signature_url,
                status: 304,
            });
        }
    };
    let loaded = load_with(root, signature, expect, |section| {
        let shard_url = sibling(url, &section.href)?;
        match fetcher.get(&shard_url, None)? {
            Fetched::Body { bytes, .. } => Ok(bytes),
            Fetched::Missing => Err(Error::NotFound { url: shard_url }),
            Fetched::NotModified => Err(Error::Http {
                url: shard_url,
                status: 304,
            }),
        }
    })?;
    Ok(Refresh::Updated {
        url: url.to_owned(),
        etag: new_etag,
        loaded: Box::new(loaded),
    })
}
