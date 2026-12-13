//! Rows for the catalogs the user added and what is inside them.

use std::path::Path;

use saleh_catalog::{Entry, Permission, Trust};
use saleh_reader::SurahId;

use crate::catalogs::store::{Kind, Record};
use crate::catalogs::{Builtin, Catalogs, Freshness, Opened, has_store, mine, now};
use crate::profile::StoreResult;
use crate::tui::messages::Messages;
use crate::tui::surahs;

pub(super) enum CatalogRow {
    Catalog(CatalogItem),
    /// Search every MP3Quran reciter.
    Search,
}

pub(super) struct CatalogItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub trust: Trust,
    pub freshness: Freshness,
    pub fetched_at: Option<i64>,
    /// Set when the last attempt to open or refresh failed.
    pub failed: bool,
    /// My catalog, with the number of entries saved in it.
    pub mine: Option<usize>,
}

impl CatalogItem {
    pub fn new(record: &Record, now: i64) -> Self {
        Self {
            id: record.id.clone(),
            title: record.title.clone(),
            source: record.source.clone(),
            trust: record.trust,
            freshness: Freshness::of(record, now),
            fetched_at: record.fetched_at,
            failed: false,
            mine: None,
        }
    }

    fn mine(count: usize, messages: &Messages) -> Self {
        Self {
            id: mine::ID.into(),
            title: messages.text("my-catalog").into_owned(),
            source: String::new(),
            trust: Trust::Unverified,
            freshness: Freshness::Local,
            fetched_at: None,
            failed: false,
            mine: Some(count),
        }
    }

    /// The trust label, or the failed update, for the list. The panel beside it has the rest.
    pub fn hint(&self, messages: &Messages) -> String {
        if let Some(count) = self.mine {
            return messages
                .format("mine-count", &[("count", &count.to_string())])
                .into_owned();
        }
        let key = if self.failed {
            "catalog-failed"
        } else {
            trust_key(self.trust)
        };
        messages.text(key).into_owned()
    }
}

/// My catalog, then the catalogs in the profile with the built-in one first,
/// then MP3Quran search. Reading the list creates nothing in a profile that
/// has none yet.
pub(super) fn catalog_rows(
    profile: &Path,
    offline: bool,
    messages: &Messages,
) -> StoreResult<Vec<CatalogRow>> {
    let now = now();
    let (mut records, saved) = if has_store(profile) {
        let catalogs = Catalogs::for_profile(profile, offline)?;
        (catalogs.store.list()?, catalogs.store.mine()?.len())
    } else {
        (
            Builtin::published()
                .map(|b| b.record())
                .into_iter()
                .collect(),
            0,
        )
    };
    records.sort_by(|a, b| {
        (a.kind != Kind::Builtin, a.title.to_lowercase(), &a.id).cmp(&(
            b.kind != Kind::Builtin,
            b.title.to_lowercase(),
            &b.id,
        ))
    });
    let mut rows = vec![CatalogRow::Catalog(CatalogItem::mine(saved, messages))];
    rows.extend(
        records
            .iter()
            .map(|record| CatalogRow::Catalog(CatalogItem::new(record, now))),
    );
    rows.push(CatalogRow::Search);
    Ok(rows)
}

pub(super) fn trust_key(trust: Trust) -> &'static str {
    match trust {
        Trust::Builtin => "trust-builtin",
        Trust::Signed => "trust-signed",
        Trust::Unverified => "trust-unverified",
    }
}

pub(super) fn freshness_key(freshness: Freshness) -> &'static str {
    match freshness {
        Freshness::Local => "catalog-local",
        Freshness::Fresh => "catalog-fresh",
        Freshness::Saved => "catalog-saved",
        Freshness::Missing => "catalog-missing",
    }
}

/// An opened catalog, shared by the screens inside it.
pub(super) struct Shelf {
    pub opened: Opened,
    pub language: &'static str,
}

impl Shelf {
    /// The name from the catalog list, so the catalog reads the same on every screen.
    pub fn title(&self) -> String {
        self.opened.record.title.clone()
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.opened.loaded.catalog.entry(id)
    }

    /// The sections to choose from, when the catalog has more than one.
    pub fn sections(&self) -> Option<Vec<SectionRow>> {
        let catalog = &self.opened.loaded.catalog;
        if catalog.root.sections.len() < 2 {
            return None;
        }
        let count = |id: Option<&str>| {
            catalog
                .entry_sections
                .iter()
                .filter(|s| s.as_deref() == id)
                .count()
        };
        let mut rows: Vec<_> = catalog
            .root
            .sections
            .iter()
            .map(|section| SectionRow {
                id: Some(section.id.clone()),
                title: section.title.get(self.language).to_owned(),
                count: count(Some(&section.id)),
            })
            .collect();
        let inline = count(None);
        if inline > 0 {
            rows.insert(
                0,
                SectionRow {
                    id: None,
                    title: self.title(),
                    count: inline,
                },
            );
        }
        Some(rows)
    }

    /// The entries of one section, or of the whole catalog.
    pub fn entries(&self, section: Option<Option<&str>>) -> Vec<EntryRow> {
        let catalog = &self.opened.loaded.catalog;
        catalog
            .entries
            .iter()
            .zip(&catalog.entry_sections)
            .filter(|(_, s)| section.is_none_or(|section| s.as_deref() == section))
            .map(|(entry, _)| EntryRow {
                id: entry.id().to_owned(),
                title: entry.title(self.language),
                kind: kind_key(entry),
                hint: entry_hint(entry, self.language),
            })
            .collect()
    }

    /// Publisher, trust, permission and update time, for the Details panel.
    pub fn about(&self, entry: Option<&Entry>, messages: &Messages) -> String {
        if self.opened.record.kind == Kind::Mine {
            return messages.text("mine-about").into_owned();
        }
        let loaded = &self.opened.loaded;
        let root = &loaded.catalog.root;
        let mut lines = vec![format!(
            "{}: {}",
            messages.text("catalog-publisher"),
            root.publisher.name
        )];
        lines.push(format!(
            "{}: {}",
            messages.text("catalog-trust"),
            messages.text(trust_key(loaded.trust))
        ));
        if let Some(permission) = entry.and_then(stream_permission) {
            lines.push(format!(
                "{}: {}",
                messages.text("catalog-permission"),
                messages.text(permission_key(permission))
            ));
        }
        if let Some(updated) = &root.updated {
            lines.push(format!(
                "{}: {}",
                messages.text("catalog-updated"),
                short_time(updated.as_str())
            ));
        }
        if loaded.expired {
            lines.push(messages.text("catalog-expired").into_owned());
        }
        if self.opened.warning.is_some() {
            lines.push(messages.text("catalog-saved-copy").into_owned());
        }
        lines.join("\n")
    }
}

pub(super) struct SectionRow {
    pub id: Option<String>,
    pub title: String,
    pub count: usize,
}

pub(super) struct EntryRow {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
    pub hint: String,
}

fn kind_key(entry: &Entry) -> &'static str {
    match entry {
        Entry::Recitation(_) => "entry-recitation",
        Entry::Recording(_) => "entry-recording",
        Entry::Collection(_) => "entry-collection",
        Entry::Verses(_) => "entry-verses",
        Entry::Edition(_) => "entry-edition",
        Entry::Link(_) => "entry-link",
    }
}

fn entry_hint(entry: &Entry, language: &str) -> String {
    match entry {
        Entry::Recitation(e) => {
            let surahs = e.surahs.surahs();
            match (surahs.first(), surahs.last()) {
                (Some(first), Some(last)) if surahs.len() > 1 => {
                    format!("{}–{}", first.number(), last.number())
                }
                (Some(only), _) => surahs::name(*only).into(),
                _ => String::new(),
            }
        }
        Entry::Recording(e) => e
            .reciter
            .as_ref()
            .map(|r| r.name.get(language).to_owned())
            .unwrap_or_default(),
        Entry::Collection(e) => e.entries.len().to_string(),
        Entry::Verses(e) => e.entries.len().to_string(),
        Entry::Edition(e) => e.language.clone(),
        Entry::Link(_) => String::new(),
    }
}

pub(super) fn stream_permission(entry: &Entry) -> Option<Permission> {
    match entry {
        Entry::Recitation(e) => Some(e.rights.stream),
        Entry::Recording(e) => Some(e.rights.stream),
        _ => None,
    }
}

fn permission_key(permission: Permission) -> &'static str {
    match permission {
        Permission::Allowed => "permission-allowed",
        Permission::Forbidden => "permission-forbidden",
        Permission::Unknown => "permission-unknown",
    }
}

/// `2026-12-13T03:00:00Z` → `2026-12-13 03:00 UTC`.
fn short_time(value: &str) -> String {
    match (value.get(..10), value.get(11..16)) {
        (Some(day), Some(time)) if value.ends_with('Z') => format!("{day} {time} UTC"),
        _ => value.to_owned(),
    }
}

/// The time a catalog was last downloaded, for the Details panel.
pub(super) fn fetched_time(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

pub(super) fn surah_rows(entry: &Entry) -> Vec<SurahId> {
    match entry {
        Entry::Recitation(e) => e.surahs.surahs().to_vec(),
        _ => Vec::new(),
    }
}
