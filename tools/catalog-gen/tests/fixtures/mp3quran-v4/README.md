# MP3Quran v4 generator fixtures

Saved responses in the shape of `https://api.mp3quran.net/v4`, read by
`catalog-gen --fixture`.

| File | Request path |
| --- | --- |
| `reciters.LANG.json` | `/v4/reciters?all=true` with `Accept-Language: LANG` |
| `recitations/RECITER.json` | `/v4/recitations?all=true&reciter=RECITER` |

`recitations/mahmoud-husary.json` is the first two sets returned on
2026-12-12. The other files are synthetic and cover a set without a permanent
code, a set with two riwayahs, an empty coverage list and a reciter with no
Indonesian name.
