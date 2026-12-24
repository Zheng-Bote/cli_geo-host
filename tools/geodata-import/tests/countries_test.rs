use geodata_import::countries::build;

const SUPPLEMENTAL: &str = r#"
<group type="150" contains="155 039"/>
<group type="155" contains="DE FR"/>
<group type="155" contains="DD" status="deprecated"/>
<group type="039" contains="XK"/>
<group type="EU" contains="DE FR" grouping="true"/>
"#;
const EN: &str = r#"
<territory type="150">Europe</territory>
<territory type="155">Western Europe</territory>
<territory type="039">Southern Europe</territory>
<territory type="DE">Germany</territory>
<territory type="FR">France</territory>
<territory type="FR" alt="short">FR short</territory>
<territory type="XK">Kosovo</territory>
"#;

// The table takes geography only and keeps XK, but no codes outside ISO 3166-1.
#[test]
fn builds_table_from_cldr() {
    let regions = "<id type='region' idStatus='regular'>\n DE FR EA XK\n</id>";
    let table = build(SUPPLEMENTAL, EN, regions).unwrap();
    let rows: Vec<&str> = table.lines().skip(1).collect();
    assert_eq!(
        rows,
        [
            "DE\tGermany\tEurope\tWestern Europe",
            "FR\tFrance\tEurope\tWestern Europe",
            "XK\tKosovo\tEurope\tSouthern Europe",
        ]
    );
}

// A code without region is an error, nothing is made up.
#[test]
fn incomplete_entry_is_an_error() {
    let regions = "<id type='region' idStatus='regular'>\n DE~F\n</id>";
    assert!(build(SUPPLEMENTAL, EN, regions).is_err());
}
