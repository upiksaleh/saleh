# MP3Quran v4 catalog fixtures

These English JSON responses come from `https://api.mp3quran.net/v4` on
2026-12-12. The recitation list retains the first two results, and the set
responses omit fields the adapter does not use.

| File | Request path |
| --- | --- |
| `reciters.json` | `/v4/reciters?all=true&q=hussary` |
| `recitations.json` | `/v4/recitations?all=true&reciter=mahmoud-husary` |
| `recitation.json` | `/v4/recitations/mahmoud-husary/r1` |
| `surah.json` | `/v4/recitations/mahmoud-husary/r1/surahs/1` |

CLI tests replay the media URL with synthetic MP3 frames for downloads and
check the URL passed to the mpv substitute for streams.
