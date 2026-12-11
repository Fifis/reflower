# Spelling dictionaries

Each Hunspell pair is kept unmodified, except for its file name, beside its upstream README, which carries its
licence. The British and American pairs are compiled into the WebAssembly module (`src/lexicon.rs`). The French,
Russian, and Ukrainian pairs are not: the build copies them into `packs/` and the browser fetches one only when the
reader chooses that dictionary (`web/packs.js`, `web/packs/packs.json`).

| Tag   | Files                                  | Upstream path                       | Upstream README     | Licence                  |
|-------|----------------------------------------|-------------------------------------|---------------------|--------------------------|
| en-GB | `en_GB.aff`, `en_GB.dic`               | —                                   | `README_en_GB.txt`  | see README               |
| en-US | `en_US.aff`, `en_US.dic`               | —                                   | `README_en_US.txt`, `README.txt` | see README  |
| fr-FR | `fr_FR.aff`, `fr_FR.dic` (`fr.aff`, `fr.dic` upstream) | `fr_FR/dictionaries/` | `README_fr_FR.txt` (`README_dict_fr.txt`) | MPL 2.0 (Dicollecte, version 7.7) |
| ru-RU | `ru_RU.aff`, `ru_RU.dic`               | `ru_RU/`                            | `README_ru_RU.txt`  | BSD-style, © 1997–2008 Alexander I. Lebedev |
| uk-UA | `uk_UA.aff`, `uk_UA.dic`               | `uk_UA/`                            | `README_uk_UA.txt`  | MPL 1.1                  |

The French, Russian, and Ukrainian pairs were downloaded on 2026-12-11 from the LibreOffice dictionaries mirror,
<https://github.com/LibreOffice/dictionaries>, branch `master` (commit `79195b017e6d70151337856c59e7d13d311d6630`).
All three declare `SET UTF-8`. The Russian and Ukrainian pairs use single-character flags. The French pair declares
`FLAG long` (two-character flags such as `S.`), which `src/lexicon.rs` reads by giving each flag one private-use
character, and uses continuation classes (`SFX S. 0 0/L'D'Q'`); the recogniser applies one affix step and sets
continuation classes aside, so forms that need two steps are not recognised.

SHA-256 of the files as downloaded:

```
c176610cd5dc4846806a65ddd029f422d87978bf58f224aa44222662a16a2de5  fr_FR.aff
b78a868e31dd6e373b6c3217969afb898a9acde828a5e7ef97308da42218c88c  fr_FR.dic
38ce7d4af78e211e9bafe4bf7e3d6a2c420591136cb738ec6648f8fdf6524cd7  ru_RU.aff
f6047416a0204adbecf3a451b874ec8a97ee37e2cbc714466ef04d8dbcc0d6fc  ru_RU.dic
2219dd15e9802adebc45722c60943b1472640260491af38dd3e43b07e75585e6  uk_UA.aff
2e5a9e67be63bdb089b3459addb5d71113319d13768e277bcae20f3cc1ad5a93  uk_UA.dic
```

`NEEDAFFIX` (French) and `IGNORE` (the Ukrainian combining stress mark, so «ко́вдра» is recognised) are supported.
Other directives that the recogniser does not interpret, such as `KEEPCASE`, are ignored. The Ukrainian pair writes some affix
conditions as regular expressions, with alternation (`(^|[^о])стертися`, 238 rows) and a negative look-behind
(`(?<!і)[з]ватися`, 25 rows); `src/lexicon.rs` reads them as written and rewrites the look-behind, which the `regex`
crate lacks, to the equivalent `(?:^|[^і])`. Hunspell itself would take these conditions literally and never apply
those rows.
