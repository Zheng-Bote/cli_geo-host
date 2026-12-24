# geodata-import

Developer tool that rebuilds the embedded geodata (ADR 0002). It is not part of the delivery. Update data only on purpose, in a commit of its own that names the date and the new SHA-256, and update `NOTICE`.

| File | Input directory | Source |
| :--- | :--- | :--- |
| `data/places.bin` | `cities1000.txt`, `alternateNamesV2.txt` (unzipped), `admin1CodesASCII.txt`, `admin2Codes.txt`, `countryInfo.txt` | <https://download.geonames.org/export/dump/> |
| `data/countries.tsv` | `common/supplemental/supplementalData.xml`, `common/main/en.xml`, `common/validity/region.xml` | <https://github.com/unicode-org/cldr>, tag `release-49-1` |

```sh
cargo run --release -p geodata-import -- places --input <dir> --output data/places.bin --date <YYYY-MM-DD>
cargo run --release -p geodata-import -- countries --input <dir> --output data/countries.tsv
```

The SHA-256 of `data/countries.tsv` is `61fa5a55f9b261866ee68118e7d6f7c674e751e6115c65e28b62ba19c6276297`.
