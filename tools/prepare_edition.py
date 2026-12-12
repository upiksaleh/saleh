#!/usr/bin/env python3
"""Prepare a complete Saleh edition directly from a reviewed publisher export."""

import argparse
import hashlib
from http.client import HTTPException
import json
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from urllib.request import Request, urlopen

TANZIL_URL = (
    "https://tanzil.net/pub/download/index.php?quranType=uthmani&outType=txt-2"
    "&marks=true&sajdah=true&tatweel=true&agree=true"
)
TANZIL_SHA256 = "6933e133dd56db778c801bf738848454e43648105a151e8d84d86a7cae39ec5f"
QURANENC_CATALOG = "https://quranenc.com/api/v1/translations/list/id?localization=en"
QURANENC_KEY = "indonesian_affairs"
QURANENC_VERSION = "1.0.1"
QURANENC_URL = "https://quranenc.com/downloads/xml/indonesian_affairs_v1.0.1-xml.1.xml"
QURANENC_SHA256 = "45d0014236443e91af1338fe7b60f9e20741c6ff5b4ee82ead960d111f91071b"
QURANENC_TITLE = "Indonesian Translation - Ministry of Religious Affairs"
QURANENC_CREDIT_SHA256 = "c32dfb0bc72ff2845301a178ddde23a48e7b89c6b62629eff4f90cda7a112065"
# SHA-256 of "surah:ayah\n" for every address in Tanzil Quran Metadata v1.0.
ADDRESSES_SHA256 = "f9c9cb652ffee3a0aa29f06eb9cc591a1794efeb318b3ce95f9f4b302897c693"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def fetch(url, expected=None):
    request = Request(url, headers={"User-Agent": "Saleh (https://github.com/upiksaleh/saleh)"})
    with urlopen(request, timeout=45) as response:
        # Both reviewed exports and the catalog fit within 2 MiB.
        data = response.read(2 * 1024 * 1024 + 1)
    if len(data) > 2 * 1024 * 1024:
        raise ValueError(f"{url} exceeds the reviewed download size")
    if expected and digest(data) != expected:
        raise ValueError(f"{url} has changed (SHA-256 {digest(data)}). Check for an updated recipe.")
    return data


def tanzil():
    data = fetch(TANZIL_URL, TANZIL_SHA256)
    rows, marker, block = data.decode("utf-8").partition("# PLEASE DO NOT REMOVE")
    if not marker:
        raise ValueError("missing Tanzil copyright block")
    notice = marker + block
    verses = []
    for line in rows.rstrip("\n").split("\n"):
        surah, ayah, text = line.split("|", 2)
        verses.append({"surah": int(surah), "ayah": int(ayah), "text": text})
    manifest = {
        "provider": "tanzil", "id": "uthmani", "revision": "1.1",
        "kind": "arabic_text", "language": "ar",
        "source_file": {"url": TANZIL_URL, "sha256": TANZIL_SHA256, "reviewed_on": "2026-12-12"},
        "attribution": {
            "publisher": "Tanzil Project", "source_url": "https://tanzil.net/",
            "license_url": "https://tanzil.net/docs/Text_License", "notice": notice,
        },
    }
    return manifest, verses


def quranenc():
    catalog = json.loads(fetch(QURANENC_CATALOG))
    matches = [entry for entry in catalog["translations"] if entry["key"] == QURANENC_KEY]
    reviewed = {
        "version": QURANENC_VERSION, "language_iso_code": "id", "xml_url": QURANENC_URL,
        "title": QURANENC_TITLE,
    }
    if len(matches) != 1 or any(matches[0].get(k) != v for k, v in reviewed.items()):
        raise ValueError("QuranEnc's current edition differs from this recipe. Check for an updated recipe.")
    credit = matches[0].get("description")
    if not isinstance(credit, str) or digest(credit.encode("utf-8")) != QURANENC_CREDIT_SHA256:
        raise ValueError("QuranEnc's translation credit has changed. Check for an updated recipe.")
    root = ET.fromstring(fetch(QURANENC_URL, QURANENC_SHA256))
    meta = root.find("meta")
    info = "\n".join(f"{entry.tag}: {entry.text}" for entry in meta)
    notice = (
        f"{QURANENC_TITLE}\n{credit}\nPublisher and source: QuranEnc.com\n"
        f"Translation version: {QURANENC_VERSION}\n{info}\n"
        "Report translation feedback using the comment box for the verse at the source URL."
    )
    verses = []
    for chapter in root.findall("sura_list/sura"):
        for verse in chapter.findall("aya"):
            row = {
                "surah": int(chapter.attrib["number"]), "ayah": int(verse.attrib["number"]),
                "text": verse.findtext("translation"),
            }
            notes = verse.findtext("footnotes")
            if notes is None or not row["text"]:
                raise ValueError(f"incomplete translation at {row['surah']}:{row['ayah']}")
            if notes:
                row["footnotes"] = notes
            verses.append(row)
    manifest = {
        "provider": "quranenc", "id": QURANENC_KEY, "revision": QURANENC_VERSION,
        "kind": "translation", "language": "id", "translator": "Indonesian Ministry of Religious Affairs",
        "source_file": {"url": QURANENC_URL, "sha256": QURANENC_SHA256, "reviewed_on": "2026-12-12"},
        "attribution": {
            "publisher": "QuranEnc.com", "source_url": meta.findtext("url"),
            "license_url": "https://quranenc.com/en/home/about/conditions", "notice": notice,
        },
    }
    return manifest, verses


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


def prepare(edition, destination):
    if destination.exists():
        raise ValueError(f"{destination} already exists. Choose a new directory.")
    manifest, verses = tanzil() if edition == "tanzil" else quranenc()
    addresses = "".join(f"{v['surah']}:{v['ayah']}\n" for v in verses).encode("ascii")
    if digest(addresses) != ADDRESSES_SHA256:
        raise ValueError("publisher verse addresses do not match the complete Kufan numbering")
    payload = json_bytes({"notice": manifest["attribution"]["notice"], "verses": verses})
    manifest.update({
        "schema_version": 2, "numbering": "kufan", "first_surah": 1, "last_surah": 114,
        "verses_sha256": digest(payload),
    })
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        package = Path(temporary) / "edition"
        package.mkdir()
        (package / "verses.json").write_bytes(payload)
        (package / "manifest.json").write_bytes(json_bytes(manifest))
        package.rename(destination)
    print(f"Prepared {destination} ({len(verses)} verses, revision {manifest['revision']}).")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("edition", choices=["tanzil", "quranenc"])
    parser.add_argument("directory", type=Path, help="new package directory")
    args = parser.parse_args()
    try:
        prepare(args.edition, args.directory)
    except (OSError, HTTPException, ValueError, KeyError, ET.ParseError) as error:
        sys.exit(f"Cannot prepare edition: {error}")


if __name__ == "__main__":
    main()
