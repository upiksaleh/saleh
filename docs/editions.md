# Reading editions from Tanzil and QuranEnc

Use the commands in [Install an edition for offline reading](../README.md#install-an-edition-for-offline-reading) from a Saleh checkout with Python 3.8 or later. The first command builds the CLI. Each Python invocation contacts the publisher and creates a new package directory. You can run either independently. Installing, reading and opening bookmarks use local files.

## Editions and terms

| Source | Edition | What the package preserves |
|---|---|---|
| [Tanzil Project](https://tanzil.net/download/) | Uthmani 1.1, numbered UTF-8 text | All 6,236 verses in the publisher’s order, including its handling of opening basmalas. The download includes pause marks, sajdah signs and tatweel below superscript alefs. Rub-el-hizb signs and sequential tanweens are disabled. |
| [QuranEnc.com](https://quranenc.com/en/browse/indonesian_affairs) | Indonesian Ministry of Religious Affairs, developed under Rowwad Translation Center supervision, QuranEnc edition `indonesian_affairs` 1.0.1 | The complete versioned XML export, represented as 6,236 translations and the footnotes attached to 825 of them. The document information from the XML, credit and version are included in the package. |

Both editions cover surahs 1–114. Preparation checks every surah and ayah in order against the addresses from the publisher’s metadata. The reader also checks the number of ayahs in each surah when it opens the package. [Tanzil Quran Metadata v1.0](https://tanzil.net/docs/Quran_Metadata)

Tanzil authorizes verbatim copying and distribution with its full copyright notice, credit and link. The tool requests the download under these terms and keeps the export’s own notice in both package files. The reader’s source view and CLI output credit Tanzil. Subscribe to the publisher’s update list for critical text corrections. [Text license](https://tanzil.net/docs/Text_License) · [Updates](https://tanzil.net/updates/)

QuranEnc permits downloading and republication subject to its conditions. Keep the complete text, footnotes and document information, credit the publisher and source, include the edition version, keep the translation current, and follow the advertising conditions. Saleh displays the local translation without ads. To report a translation issue, open the verse on QuranEnc and use its comment box. Include the edition key, version and verse address. [Terms](https://quranenc.com/en/home/about/conditions) · [Edition and feedback](https://quranenc.com/en/browse/indonesian_affairs)

## Check for updates and install them

The checkout supplies the preparation tool. It downloads each export from the publisher directly. Each package manifest records the source URL and the locally reviewed SHA-256 of the complete source file. The following digests identify the bytes checked on 2026-12-12.

| Input | SHA-256 |
|---|---|
| Tanzil Uthmani numbered text, with notice | `6933e133dd56db778c801bf738848454e43648105a151e8d84d86a7cae39ec5f` |
| QuranEnc `indonesian_affairs_v1.0.1-xml.1.xml` | `45d0014236443e91af1338fe7b60f9e20741c6ff5b4ee82ead960d111f91071b` |

When online, check the [Tanzil updates](https://tanzil.net/updates/) and the [QuranEnc version check](https://quranenc.com/check/indonesian_affairs/v1.0.1-xml.1). Use the latest checkout and run the preparation command with a new directory. For QuranEnc, each run checks the current catalog entry for the edition version, credit and XML download. Preparation stops if the entry has changed, the export fails its digest check or the download fails. A changed export needs a reviewed recipe. The sources continue to provide updates directly.

After successful preparation, run `saleh --offline quran install NEW_DIRECTORY`. This activates the new installation. A bookmark continues to open the installed revision it cites, including its original translation and footnotes. Run `saleh quran editions` to see the installed versions.

To update the recipe for a newly issued edition, verify the source terms and options, the catalog credit and version, and the document’s metadata. Compare all addresses against Tanzil’s verse counts and compare the generated text, notices and every translation footnote against the new export. Record the new source digest and date, update the version-specific links and test installation with the prior revision still present. [Tanzil downloads](https://tanzil.net/download/) · [QuranEnc catalog API](https://quranenc.com/en/home/api)
