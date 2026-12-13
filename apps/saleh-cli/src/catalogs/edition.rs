//! Installing text editions that a catalog lists as `edition` entries.
//!
//! The package is an uncompressed tar archive holding `manifest.json` and
//! `verses.json`, the same two files as a local edition directory. The archive
//! must match the entry's `sha256` (and `bytes` when given) before anything is
//! unpacked, and the manifest must match `manifest_sha256` when given. The
//! files then go through the usual installation, so a failed download or a
//! damaged package leaves the active revision as it was.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use saleh_catalog::url::{HttpsUrl, host_allowed};
use saleh_catalog::verify::sha256_hex;
use saleh_catalog::{Catalog, Edition, Permission};
use saleh_reader::Reader;

use crate::editions::{Installation, Library};
use crate::profile::StoreResult;

/// The largest package Saleh downloads.
pub(crate) const MAX_PACKAGE_BYTES: u64 = 64 * 1024 * 1024;

const PACKAGE_FILES: [&str; 2] = ["manifest.json", "verses.json"];
const BLOCK: usize = 512;

/// Download the package of `edition` over HTTPS, following redirects only to
/// the catalog's media hosts.
pub(crate) fn download(catalog: &Catalog, edition: &Edition) -> StoreResult<Vec<u8>> {
    let limit = edition
        .package
        .bytes
        .map_or(MAX_PACKAGE_BYTES, |bytes| bytes.min(MAX_PACKAGE_BYTES));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let hosts = &catalog.root.media_hosts;
    let mut url = edition.package.url.clone();
    for _ in 0..6 {
        let parsed = HttpsUrl::parse(&url)?;
        if !host_allowed(parsed.host(), hosts) {
            return Err(format!(
                "{url} is not on one of the catalog's media hosts ({})",
                hosts.join(", ")
            )
            .into());
        }
        let mut response = agent
            .get(&url)
            .call()
            .map_err(|e| format!("cannot download {url}: {e}"))?;
        let status = response.status();
        if status.is_redirection() {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| format!("{url} redirects without a location"))?;
            url = if location.starts_with('/') && !location.starts_with("//") {
                format!("https://{}{location}", parsed.host())
            } else {
                location.to_owned()
            };
            continue;
        }
        if !status.is_success() {
            return Err(format!("cannot download {url}: HTTP {}", status.as_u16()).into());
        }
        let mut bytes = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("cannot download {url}: {e}"))?;
        if bytes.len() as u64 > limit {
            return Err(format!("{url} is larger than {limit} bytes").into());
        }
        return Ok(bytes);
    }
    Err(format!("{} redirects too many times", edition.package.url).into())
}

/// Check `package` against `edition`, unpack it, and install it into `library`.
pub(crate) fn install(
    library: &Library,
    edition: &Edition,
    package: &[u8],
) -> StoreResult<Installation> {
    if edition.rights.download == Permission::Forbidden {
        return Err(format!("the publisher does not allow downloading {}", edition.id).into());
    }
    if let Some(bytes) = edition.package.bytes {
        if package.len() as u64 != bytes {
            return Err(format!(
                "the package of {} has {} bytes; the catalog says {bytes}",
                edition.id,
                package.len()
            )
            .into());
        }
    }
    if sha256_hex(package) != edition.package.sha256 {
        return Err(format!(
            "the package of {} does not match the catalog's sha256",
            edition.id
        )
        .into());
    }
    let staging = tempfile::tempdir()?;
    unpack(package, staging.path())?;
    let reader = Reader::open_package(staging.path())?;
    if let Some(expected) = &edition.package.manifest_sha256 {
        if reader.manifest_sha256() != expected {
            return Err(format!(
                "the manifest of {} does not match the catalog's manifest_sha256",
                edition.id
            )
            .into());
        }
    }
    if reader.kind().as_str() != edition.edition_type {
        return Err(format!(
            "{} is listed as {} but the package holds {}",
            edition.id,
            edition.edition_type,
            reader.kind().as_str()
        )
        .into());
    }
    if reader.edition().language != edition.language {
        return Err(format!(
            "{} is listed in language {} but the package is in {}",
            edition.id,
            edition.language,
            reader.edition().language
        )
        .into());
    }
    library.install(staging.path())
}

/// Write the two package files of a ustar archive into `directory`.
/// Anything else in the archive, other than the archive's own folder entry,
/// is refused.
fn unpack(archive: &[u8], directory: &Path) -> StoreResult<()> {
    let mut found = [false; PACKAGE_FILES.len()];
    let mut offset = 0;
    while offset + BLOCK <= archive.len() {
        let header = &archive[offset..offset + BLOCK];
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let checksum = octal(&header[148..156]).ok_or("damaged tar header")?;
        let sum: u64 = header
            .iter()
            .enumerate()
            .map(|(i, &b)| {
                if (148..156).contains(&i) {
                    32
                } else {
                    u64::from(b)
                }
            })
            .sum();
        if sum != checksum {
            return Err("damaged tar header".into());
        }
        let name = field(&header[0..100]);
        let prefix = if &header[257..262] == b"ustar" {
            field(&header[345..500])
        } else {
            ""
        };
        let path = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let path = path.trim_start_matches("./");
        let size = usize::try_from(octal(&header[124..136]).ok_or("damaged tar header")?)?;
        let body = offset + BLOCK;
        let end = body.checked_add(size).ok_or("damaged tar header")?;
        if end > archive.len() {
            return Err("the package archive is cut short".into());
        }
        match header[156] {
            b'0' | 0 => {
                let index = PACKAGE_FILES
                    .iter()
                    .position(|file| *file == path)
                    .ok_or_else(|| format!("the package holds an unexpected file {path}"))?;
                if found[index] {
                    return Err(format!("the package holds {path} twice").into());
                }
                found[index] = true;
                fs::write(directory.join(PACKAGE_FILES[index]), &archive[body..end])?;
            }
            b'5' if path.is_empty() || path == "." => (),
            _ => return Err(format!("the package holds an unexpected entry {path}").into()),
        }
        offset = body + size.div_ceil(BLOCK) * BLOCK;
    }
    if let Some(missing) = PACKAGE_FILES
        .iter()
        .zip(found)
        .find_map(|(file, found)| (!found).then_some(file))
    {
        return Err(format!("the package has no {missing}").into());
    }
    Ok(())
}

fn field(bytes: &[u8]) -> &str {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    std::str::from_utf8(&bytes[..end]).unwrap_or("\u{fffd}")
}

fn octal(bytes: &[u8]) -> Option<u64> {
    let text = field(bytes).trim_matches(|c: char| c == ' ' || c == '\0');
    if text.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(text, 8).ok()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A ustar archive of `files`, as `tar --format=ustar` writes it.
    pub(crate) fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, body) in files {
            let mut header = [0u8; BLOCK];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[100..107].copy_from_slice(b"0000644");
            header[108..115].copy_from_slice(b"0000000");
            header[116..123].copy_from_slice(b"0000000");
            header[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
            header[136..147].copy_from_slice(b"00000000000");
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            header[148..156].copy_from_slice(b"        ");
            let sum: u32 = header.iter().map(|&b| u32::from(b)).sum();
            header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
            out.extend_from_slice(&header);
            out.extend_from_slice(body);
            out.resize(out.len().div_ceil(BLOCK) * BLOCK, 0);
        }
        out.resize(out.len() + 2 * BLOCK, 0);
        out
    }

    #[test]
    fn unpacks_the_two_package_files() {
        let archive = tar(&[("./manifest.json", b"{}"), ("verses.json", b"[]")]);
        let dir = tempfile::tempdir().unwrap();
        unpack(&archive, dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join("manifest.json")).unwrap(), b"{}");
        assert_eq!(fs::read(dir.path().join("verses.json")).unwrap(), b"[]");
    }

    #[test]
    fn refuses_archives_with_other_or_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let extra = tar(&[
            ("manifest.json", b"{}"),
            ("verses.json", b"[]"),
            ("../evil", b"x"),
        ]);
        assert!(
            unpack(&extra, dir.path())
                .unwrap_err()
                .to_string()
                .contains("unexpected file")
        );
        let missing = tar(&[("manifest.json", b"{}")]);
        assert!(
            unpack(&missing, dir.path())
                .unwrap_err()
                .to_string()
                .contains("no verses.json")
        );
        let mut damaged = tar(&[("manifest.json", b"{}"), ("verses.json", b"[]")]);
        damaged[0] = b'x';
        assert!(
            unpack(&damaged, dir.path())
                .unwrap_err()
                .to_string()
                .contains("damaged")
        );
        let short = &tar(&[("manifest.json", b"{}")])[..BLOCK + 1];
        assert!(unpack(short, dir.path()).is_err());
    }

    fn fixture(name: &str) -> (Vec<u8>, Vec<u8>) {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/saleh-reader/tests/fixtures")
            .join(name);
        (
            fs::read(dir.join("manifest.json")).unwrap(),
            fs::read(dir.join("verses.json")).unwrap(),
        )
    }

    fn package(manifest: &[u8], verses: &[u8]) -> Vec<u8> {
        tar(&[("manifest.json", manifest), ("verses.json", verses)])
    }

    fn entry(package: &[u8], manifest: &[u8]) -> Edition {
        serde_json::from_value(serde_json::json!({
            "id": "translation-a",
            "type": "translation",
            "language": "id",
            "package": {
                "url": "https://example.org/translation-a.tar",
                "sha256": sha256_hex(package),
                "manifest_sha256": sha256_hex(manifest),
                "bytes": package.len(),
            },
            "rights": {"download": "allowed"},
        }))
        .unwrap()
    }

    fn revision_two(manifest: &[u8]) -> Vec<u8> {
        let mut value: serde_json::Value = serde_json::from_slice(manifest).unwrap();
        value["revision"] = "2".into();
        serde_json::to_vec_pretty(&value).unwrap()
    }

    fn refused(result: StoreResult<Installation>) -> String {
        match result {
            Ok(_) => panic!("the package was installed"),
            Err(error) => error.to_string(),
        }
    }

    fn active(library: &Library) -> Vec<(String, String)> {
        library
            .installations(true)
            .unwrap()
            .into_iter()
            .map(|i| (i.edition_id, i.revision))
            .collect()
    }

    #[test]
    fn installs_an_edition_package_and_a_new_revision() {
        let profile = tempfile::tempdir().unwrap();
        let library = Library::new(profile.path().to_owned());
        let (manifest, verses) = fixture("translation-a");
        let first = package(&manifest, &verses);
        let installed = install(&library, &entry(&first, &manifest), &first).unwrap();
        assert_eq!(installed.revision, "1");
        assert!(installed.active);

        let manifest_two = revision_two(&manifest);
        let second = package(&manifest_two, &verses);
        install(&library, &entry(&second, &manifest_two), &second).unwrap();
        assert_eq!(active(&library), [("translation-a".into(), "2".into())]);
        assert_eq!(library.installations(false).unwrap().len(), 2);
    }

    #[test]
    fn a_damaged_or_mismatched_package_keeps_the_active_revision() {
        let profile = tempfile::tempdir().unwrap();
        let library = Library::new(profile.path().to_owned());
        let (manifest, verses) = fixture("translation-a");
        let first = package(&manifest, &verses);
        install(&library, &entry(&first, &manifest), &first).unwrap();

        let manifest_two = revision_two(&manifest);
        let second = package(&manifest_two, &verses);
        let listed = entry(&second, &manifest_two);

        let mut corrupt = second.clone();
        let last = corrupt.len() - 2 * BLOCK - 1;
        corrupt[last] ^= 1;
        let error = refused(install(&library, &listed, &corrupt));
        assert!(error.to_string().contains("sha256"), "{error}");

        let error = refused(install(&library, &listed, &second[..second.len() - BLOCK]));
        assert!(error.to_string().contains("bytes"), "{error}");

        let mut other_manifest = listed.clone();
        other_manifest.package.manifest_sha256 = Some(sha256_hex(&manifest));
        let error = refused(install(&library, &other_manifest, &second));
        assert!(error.to_string().contains("manifest_sha256"), "{error}");

        let mut arabic = listed.clone();
        arabic.edition_type = "arabic_text".into();
        let error = refused(install(&library, &arabic, &second));
        assert!(
            error.to_string().contains("listed as arabic_text"),
            "{error}"
        );

        let mut forbidden = listed.clone();
        forbidden.rights.download = Permission::Forbidden;
        let error = refused(install(&library, &forbidden, &second));
        assert!(error.to_string().contains("does not allow"), "{error}");

        assert_eq!(active(&library), [("translation-a".into(), "1".into())]);
    }
}
