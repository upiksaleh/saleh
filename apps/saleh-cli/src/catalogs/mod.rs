//! Catalogs the user added: download, cache, pinned keys and fallbacks.

pub(crate) mod cli;
pub(crate) mod edition;
pub(crate) mod mine;
pub(crate) mod play;
pub(crate) mod rss;
pub(crate) mod store;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use saleh_catalog::fetch::{Fetched, Fetcher, Refresh, refresh};
use saleh_catalog::url::{HttpsUrl, github};
use saleh_catalog::{Cache, Error, Expect, Loaded, PublicKey, Trust, load_file};

use crate::profile::{StoreResult, cache_directory, data_directory};
use store::{Kind, Record, Store};

/// How long a downloaded copy counts as current.
pub(crate) const BUILTIN_FRESH_SECONDS: i64 = 6 * 60 * 60;
pub(crate) const OTHER_FRESH_SECONDS: i64 = 24 * 60 * 60;

/// The public key of the built-in catalog, published beside it as `catalog.pub`.
pub(crate) const BUILTIN_KEY: Option<&str> =
    Some("RWROn9w//mIPzDjVNFmlqjaL7qz9aCSE0PO0kerj/NMuGlQGcWZVpK68");
pub(crate) const BUILTIN_ID: &str = "saleh";
/// Where the built-in catalog is published, tried in order.
pub(crate) const BUILTIN_LOCATIONS: [&str; 3] = [
    "https://upiksaleh.github.io/saleh-catalog/catalog.json",
    "https://cdn.jsdelivr.net/gh/upiksaleh/saleh-catalog@main/catalog.json",
    "https://raw.githubusercontent.com/upiksaleh/saleh-catalog/main/catalog.json",
];

/// The catalog every profile starts with: its pinned key and locations.
#[derive(Clone)]
pub(crate) struct Builtin {
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) locations: Vec<String>,
}

impl Builtin {
    pub(crate) fn published() -> Option<Self> {
        BUILTIN_KEY.map(|key| Self {
            id: BUILTIN_ID.into(),
            key: key.into(),
            locations: BUILTIN_LOCATIONS.iter().map(|l| (*l).to_owned()).collect(),
        })
    }
}

impl Builtin {
    /// The record of the built-in catalog before its first download.
    pub(crate) fn record(&self) -> Record {
        Record {
            id: self.id.clone(),
            source: "built in".into(),
            kind: Kind::Builtin,
            locations: self.locations.clone(),
            title: "Saleh catalog".into(),
            trust: Trust::Builtin,
            public_key: Some(self.key.clone()),
            sequence: 0,
            etag: None,
            cached_url: None,
            added_at: now(),
            fetched_at: None,
        }
    }
}

/// Whether the profile has a catalog list yet, without creating one.
pub(crate) fn has_store(profile: &Path) -> bool {
    profile.join(store::FILE).exists()
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// How current the saved copy of a catalog is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Freshness {
    /// Read from a file on this computer each time.
    Local,
    /// Downloaded recently enough to use without asking again.
    Fresh,
    /// A copy is saved, but Saleh will ask for a newer one when it opens.
    Saved,
    /// Never downloaded.
    Missing,
}

impl Freshness {
    pub(crate) fn of(record: &Record, now: i64) -> Self {
        let interval = if record.kind == Kind::Builtin {
            BUILTIN_FRESH_SECONDS
        } else {
            OTHER_FRESH_SECONDS
        };
        match (record.kind, record.fetched_at) {
            (Kind::File, _) => Self::Local,
            (_, None) => Self::Missing,
            (_, Some(at)) if now - at < interval => Self::Fresh,
            (_, Some(_)) => Self::Saved,
        }
    }
}

/// A catalog ready to use.
pub(crate) struct Opened {
    pub(crate) record: Record,
    pub(crate) loaded: Loaded,
    /// Set when a refresh failed and the last valid copy is used instead.
    pub(crate) warning: Option<String>,
}

/// A downloaded catalog the user has not confirmed yet.
pub(crate) struct Preview {
    pub(crate) record: Record,
    pub(crate) loaded: Loaded,
    /// The key found beside the catalog (not given by the user), shown so the
    /// user can compare it before trusting it.
    pub(crate) key: Option<PublicKey>,
    /// A catalog with this ID is already added.
    pub(crate) replaces: Option<Record>,
}

pub(crate) struct Catalogs {
    pub(crate) store: Store,
    cache: Cache,
    fetcher: Fetcher,
    builtin: Option<Builtin>,
}

impl Catalogs {
    pub(crate) fn for_current_profile(offline: bool) -> StoreResult<Self> {
        Self::for_profile(&data_directory()?, offline)
    }

    pub(crate) fn for_profile(profile: &Path, offline: bool) -> StoreResult<Self> {
        let fetcher = if offline {
            Fetcher::offline()
        } else {
            Fetcher::new()
        };
        Self::open(profile, cache_directory()?, fetcher, Builtin::published())
    }

    pub(crate) fn open(
        profile: &Path,
        cache: PathBuf,
        fetcher: Fetcher,
        builtin: Option<Builtin>,
    ) -> StoreResult<Self> {
        let catalogs = Self {
            store: Store::open(profile)?,
            cache: Cache::new(cache),
            fetcher,
            builtin,
        };
        catalogs.register_builtin()?;
        Ok(catalogs)
    }

    /// Add the built-in catalog to the profile, or update its key and
    /// locations after an upgrade. A catalog the user added with the same ID
    /// is left alone.
    fn register_builtin(&self) -> StoreResult<()> {
        let Some(builtin) = &self.builtin else {
            return Ok(());
        };
        let existing = self.store.get(&builtin.id)?;
        let record = match existing {
            Some(r) if r.kind != Kind::Builtin => return Ok(()),
            Some(r)
                if r.public_key.as_deref() == Some(builtin.key.as_str())
                    && r.locations == builtin.locations =>
            {
                return Ok(());
            }
            Some(r) => Record {
                public_key: Some(builtin.key.clone()),
                locations: builtin.locations.clone(),
                ..r
            },
            None => builtin.record(),
        };
        self.store.put(&record)?;
        Ok(())
    }

    pub(crate) fn is_offline(&self) -> bool {
        self.fetcher.is_offline()
    }

    /// Download a catalog and check it, without saving anything.
    pub(crate) fn preview(
        &self,
        source: &str,
        key: Option<&str>,
        now: i64,
    ) -> StoreResult<Preview> {
        let (kind, locations) = locate(source)?;
        let given = key.map(PublicKey::decode).transpose()?;
        let load = |key: Option<&PublicKey>| -> Result<(Loaded, String), Error> {
            let expect = Expect {
                key,
                now,
                ..Expect::default()
            };
            match kind {
                Kind::File => Ok((
                    load_file(Path::new(&locations[0]), &expect)?,
                    locations[0].clone(),
                )),
                _ => match refresh(&self.fetcher, &locations, None, &expect)? {
                    Refresh::Updated { url, loaded, .. } => Ok((*loaded, url)),
                    Refresh::NotModified { url } => Err(Error::Http { url, status: 304 }),
                },
            }
        };
        let (found_key, (loaded, url)) = match load(given.as_ref()) {
            Err(Error::UnknownKey { key_id, .. }) if given.is_none() => {
                let key = self.key_beside(kind, &locations, &key_id)?;
                let loaded = load(Some(&key))?;
                (Some(key), loaded)
            }
            other => (None, other?),
        };
        let root = &loaded.catalog.root;
        if root.id == mine::ID {
            return Err(format!(
                "the catalog ID {} is kept for My catalog; import it with saleh catalog mine import",
                mine::ID
            )
            .into());
        }
        let mut all = locations;
        if kind == Kind::Url {
            for mirror in &root.mirrors {
                if !all.contains(mirror) {
                    all.push(mirror.clone());
                }
            }
        }
        let public_key = given
            .as_ref()
            .or(found_key.as_ref())
            .filter(|_| loaded.trust != Trust::Unverified)
            .map(|k| k.base64().to_owned());
        let record = Record {
            id: root.id.clone(),
            source: source.to_owned(),
            kind,
            locations: all,
            title: root.title.get("en").to_owned(),
            trust: loaded.trust,
            public_key,
            sequence: root.sequence,
            etag: None,
            cached_url: (kind == Kind::Url).then_some(url),
            added_at: now,
            fetched_at: Some(now),
        };
        Ok(Preview {
            replaces: self.store.get(&record.id)?,
            record,
            loaded,
            key: found_key,
        })
    }

    /// Save a previewed catalog and its downloaded copy.
    pub(crate) fn add(&self, preview: &Preview) -> StoreResult<()> {
        if let Some(url) = &preview.record.cached_url {
            self.cache.store(url, &preview.loaded.files)?;
        }
        self.store.put(&preview.record)?;
        Ok(())
    }

    pub(crate) fn remove(&self, id: &str) -> StoreResult<bool> {
        if id == mine::ID {
            return Err(
                "mine is My catalog; remove its entries with saleh catalog mine remove".into(),
            );
        }
        if let Some(record) = self.store.get(id)? {
            if record.kind == Kind::Builtin {
                return Err(format!("{id} is the built-in catalog and cannot be removed").into());
            }
            for url in record.cached_url.iter().chain(&record.locations) {
                if record.kind != Kind::File {
                    self.cache.remove(url)?;
                }
            }
        }
        self.store.remove(id)
    }

    /// Fetch the key published beside a signed catalog as `catalog.pub`.
    fn key_beside(&self, kind: Kind, locations: &[String], key_id: &str) -> StoreResult<PublicKey> {
        let text = match kind {
            Kind::File => std::fs::read_to_string(
                Path::new(&locations[0])
                    .parent()
                    .unwrap_or(Path::new("."))
                    .join("catalog.pub"),
            )
            .ok(),
            _ => locations.iter().find_map(|url| {
                let pub_url = HttpsUrl::parse(url).ok()?.join("catalog.pub").ok()?;
                match self.fetcher.get(pub_url.as_str(), None).ok()? {
                    Fetched::Body { bytes, .. } => String::from_utf8(bytes).ok(),
                    _ => None,
                }
            }),
        };
        let unknown = || {
            format!(
                "the catalog is signed by key {key_id}, but no public key was found beside it; \
                 pass the publisher's key with --key"
            )
        };
        let key = PublicKey::decode(&text.ok_or_else(unknown)?).map_err(|_| unknown())?;
        if key.key_id() != key_id {
            return Err(unknown().into());
        }
        Ok(key)
    }

    fn expect<'a>(&self, record: &'a Record, key: Option<&'a PublicKey>, now: i64) -> Expect<'a> {
        Expect {
            id: Some(&record.id),
            key,
            builtin: record.kind == Kind::Builtin,
            sequence: Some(record.sequence),
            now,
            allow_expired: false,
        }
    }

    /// Open a catalog: the cached copy while it is current, otherwise a new
    /// download, falling back to the last valid copy when that fails.
    pub(crate) fn open_catalog(&self, id: &str, force: bool, now: i64) -> StoreResult<Opened> {
        if id == mine::ID {
            return Ok(Opened {
                record: mine::record(&self.store)?,
                loaded: mine::open(&self.store, now)?,
                warning: None,
            });
        }
        let record = self
            .store
            .get(id)?
            .ok_or_else(|| format!("no catalog {id}; see saleh catalog list"))?;
        let key = match (record.kind, &record.public_key) {
            (Kind::Builtin, _) => match &self.builtin {
                Some(builtin) => Some(PublicKey::decode(&builtin.key)?),
                None => {
                    return Err(
                        format!("the built-in catalog {id} has no key in this version").into(),
                    );
                }
            },
            (_, Some(key)) => Some(PublicKey::decode(key)?),
            (_, None) => None,
        };
        let expect = self.expect(&record, key.as_ref(), now);
        if record.kind == Kind::File {
            let loaded = load_file(Path::new(&record.locations[0]), &expect)?;
            let root = &loaded.catalog.root;
            self.store.updated(
                id,
                root.sequence,
                root.title.get("en"),
                None,
                &record.locations[0],
                now,
            )?;
            return Ok(Opened {
                record,
                loaded,
                warning: None,
            });
        }
        let interval = if record.kind == Kind::Builtin {
            BUILTIN_FRESH_SECONDS
        } else {
            OTHER_FRESH_SECONDS
        };
        let current = record.fetched_at.is_some_and(|t| now - t < interval);
        let cached_url = record
            .cached_url
            .clone()
            .unwrap_or_else(|| record.locations[0].clone());
        let cached = || self.cache.load(&cached_url, &expect);
        if (current && !force) || self.fetcher.is_offline() {
            if let Some(loaded) = cached()? {
                return Ok(Opened {
                    record,
                    loaded,
                    warning: None,
                });
            }
            if self.fetcher.is_offline() {
                return Err(format!(
                    "catalog {id} has no saved copy yet; run saleh catalog refresh {id} without --offline"
                )
                .into());
            }
        }
        let etag = record.etag.as_ref().map(|(u, t)| (u.as_str(), t.as_str()));
        let mut result = refresh(&self.fetcher, &record.locations, etag, &expect);
        if let Ok(Refresh::NotModified { url }) = &result {
            if let Some(loaded) = self.cache.load(url, &expect)? {
                self.store.checked(id, now)?;
                return Ok(Opened {
                    record,
                    loaded,
                    warning: None,
                });
            }
            result = refresh(&self.fetcher, &record.locations, None, &expect);
        }
        match result {
            Ok(Refresh::Updated { url, etag, loaded }) => {
                self.cache.store(&url, &loaded.files)?;
                let root = &loaded.catalog.root;
                let etag = etag.as_deref().map(|t| (url.as_str(), t));
                self.store
                    .updated(id, root.sequence, root.title.get("en"), etag, &url, now)?;
                let record = self.store.get(id)?.unwrap_or(record);
                Ok(Opened {
                    record,
                    loaded: *loaded,
                    warning: None,
                })
            }
            Ok(Refresh::NotModified { url }) => Err(format!("{url} answered 304 twice").into()),
            Err(error) => match cached()? {
                Some(loaded) => Ok(Opened {
                    record,
                    loaded,
                    warning: Some(format!(
                        "could not refresh {id}, using the last valid copy: {error}"
                    )),
                }),
                None => Err(error.into()),
            },
        }
    }
}

/// Turn what the user typed into download locations or a root path.
pub(crate) fn locate(source: &str) -> StoreResult<(Kind, Vec<String>)> {
    if let Some(urls) = github(source) {
        let urls = urls.map_err(|e| format!("{source}: {e}"))?;
        return Ok((
            Kind::Url,
            urls.into_iter().map(|u| u.as_str().to_owned()).collect(),
        ));
    }
    if source.contains("://") {
        let url = HttpsUrl::parse(source).map_err(|e| format!("{source}: {e}"))?;
        return Ok((Kind::Url, vec![url.as_str().to_owned()]));
    }
    let path = Path::new(source);
    let path = if path.is_dir() {
        path.join("catalog.json")
    } else {
        path.to_owned()
    };
    let absolute =
        std::fs::canonicalize(&path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let absolute = absolute
        .to_str()
        .ok_or("the catalog path must be valid Unicode")?
        .to_owned();
    Ok((Kind::File, vec![absolute]))
}

#[cfg(test)]
mod tests;
