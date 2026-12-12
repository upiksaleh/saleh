import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import prepare_edition as editions


class PreparationTests(unittest.TestCase):
    def test_changed_publisher_file_leaves_no_package(self):
        with tempfile.TemporaryDirectory() as work, patch.object(
            editions, "urlopen", return_value=io.BytesIO(b"partial export")
        ):
            dest = Path(work) / "arabic"
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                editions.prepare("tanzil", dest)
            self.assertFalse(dest.exists())

    def test_new_catalog_version_stops_before_fetching_the_old_export(self):
        catalog = {"translations": [{"key": editions.QURANENC_KEY, "version": "next"}]}
        with tempfile.TemporaryDirectory() as work, patch.object(
            editions, "fetch", return_value=json.dumps(catalog).encode()
        ) as fetch:
            dest = Path(work) / "translation"
            with self.assertRaisesRegex(ValueError, "current edition"):
                editions.prepare("quranenc", dest)
            fetch.assert_called_once_with(editions.QURANENC_CATALOG)
            self.assertFalse(dest.exists())

    def test_incomplete_verse_sequence_leaves_no_package(self):
        partial = [{"surah": 1, "ayah": 2, "text": "Synthetic verse"}]
        with tempfile.TemporaryDirectory() as work, patch.object(
            editions, "tanzil", return_value=({}, partial)
        ):
            dest = Path(work) / "arabic"
            with self.assertRaisesRegex(ValueError, "verse addresses"):
                editions.prepare("tanzil", dest)
            self.assertFalse(dest.exists())

    def test_existing_destination_is_preserved_before_fetching(self):
        with tempfile.TemporaryDirectory() as work, patch.object(editions, "fetch") as fetch:
            dest = Path(work) / "existing"
            dest.mkdir()
            original = dest / "manifest.json"
            original.write_bytes(b"original")
            with self.assertRaisesRegex(ValueError, "already exists"):
                editions.prepare("quranenc", dest)
            fetch.assert_not_called()
            self.assertEqual(original.read_bytes(), b"original")
