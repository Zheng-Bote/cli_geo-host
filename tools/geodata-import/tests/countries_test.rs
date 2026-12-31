use geodata_import::countries::build;

const SUPPLEMENTAL: &str = r#"
<group type="150" contains="155 039"/>
<group type="155" contains="DE FR"/>
<group type="155" contains="DD" status="deprecated"/>
<group type="039" contains="XK"/>
<group type="009" contains="053"/>
<group type="053" contains="AQ"/>
<group type="EU" contains="DE FR" grouping="true"/>
"#;
const EN: &str = r#"
<territory type="150">Europe</territory>
<territory type="155">Western Europe</territory>
<territory type="039">Southern Europe</territory>
<territory type="009">Oceania</territory>
<territory type="053">Australasia</territory>
<territory type="DE">Germany</territory>
<territory type="FR">France</territory>
<territory type="FR" alt="short">FR short</territory>
<territory type="XK">Kosovo</territory>
<territory type="AQ">Antarctica</territory>
"#;
const COUNTRY_INFO: &str = "\
#ISO\tISO3\tISO-Numeric\tfips\tCountry\tCapital\tArea\tPopulation\tContinent\ttld\tCurrencyCode\tCurrencyName\tPhone\tPostal\tRegex\tLanguages\tgeonameid
DE\tDEU\t276\tGM\tGermany\tBerlin\t357021\t83000000\tEU\t.de\tEUR\tEuro\t49\t#####\t^\\d{5}$\tde\t2921044
FR\tFRA\t250\tFR\tFrance\tParis\t547030\t67000000\tEU\t.fr\tEUR\tEuro\t33\t#####\t^\\d{5}$\tfr-FR,frp,br\t3017382
XK\tXKX\t0\tKV\tKosovo\tPristina\t10908\t1800000\tEU\t\tEUR\tEuro\t383\t\t\tsq,sr\t831053
AQ\tATA\t010\tAY\tAntarctica\t\t14000000\t0\tAN\t.aq\t\t\t\t\t\t\t6697173
";

// The table takes geography only and keeps XK, enriching with GeoNames countryInfo.txt fields.
#[test]
fn builds_table_from_cldr() {
    let regions = "<id type='region' idStatus='regular'>\n AQ DE FR EA XK\n</id>";
    let table = build(SUPPLEMENTAL, EN, regions, COUNTRY_INFO).unwrap();
    let rows: Vec<&str> = table.lines().skip(1).collect();
    assert_eq!(
        rows,
        [
            "AQ\tAntarctica\tOceania\tAustralasia\tATA\t\t\t",
            "DE\tGermany\tEurope\tWestern Europe\tDEU\tBerlin\tEUR\tde",
            "FR\tFrance\tEurope\tWestern Europe\tFRA\tParis\tEUR\tfr-FR,frp,br",
            "XK\tKosovo\tEurope\tSouthern Europe\tXKX\tPristina\tEUR\tsq,sr",
        ]
    );
}

// A code without region or without GeoNames countryInfo.txt entry is an error; nothing is made up.
#[test]
fn incomplete_entry_is_an_error() {
    let regions = "<id type='region' idStatus='regular'>\n DE~F\n</id>";
    assert!(build(SUPPLEMENTAL, EN, regions, COUNTRY_INFO).is_err());

    let missing_geo = "<id type='region' idStatus='regular'>\n DE\n</id>";
    assert!(build(SUPPLEMENTAL, EN, missing_geo, "").is_err());
}
