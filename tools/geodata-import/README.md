# geodata-import

Developer tool that rebuilds the embedded geodata (ADR 0002). It is not part of the delivery. Update data only on purpose, in a commit of its own that names the date and the new SHA-256, and update `NOTICE`.

| File | Input directory | Source |
| :--- | :--- | :--- |
| `data/places.bin` | `cities1000.txt`, `alternateNamesV2.txt` (unzipped), `admin1CodesASCII.txt`, `admin2Codes.txt`, `countryInfo.txt` | <https://download.geonames.org/export/dump/> |
| `data/countries.tsv` | `common/supplemental/supplementalData.xml`, `common/main/en.xml`, `common/validity/region.xml` + GeoNames `countryInfo.txt` | <https://github.com/unicode-org/cldr>, tag `release-49-1` + <https://download.geonames.org/export/dump/> |

```sh
cargo run --release -p geodata-import -- places --input <dir> --output data/places.bin --date <YYYY-MM-DD>
cargo run --release -p geodata-import -- countries --input <dir> --output data/countries.tsv
```

The SHA-256 of `data/countries.tsv` is `bc9add394191d92803b93cdd82e07de83225187d9b5d0ea1d404fb8b9bdfe32a` (built with `countryInfo.txt` SHA-256 `79f8f59ea01cbb40438bf1856dd6c2ff201f03f8fc72d0530b2646aaf603ef04`).
