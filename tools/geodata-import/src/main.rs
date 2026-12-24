//! `geodata-import places --input <dir> --output <file> --date <YYYY-MM-DD>` and
//! `geodata-import countries --input <dir> --output <file>` (see README.md).

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: geodata-import places --input <dir> --output <places.bin> --date <YYYY-MM-DD>\n       geodata-import countries --input <dir> --output <countries.tsv>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let command = args.first().map(String::as_str);
    let result = match (
        command,
        value("--input"),
        value("--output"),
        value("--date"),
    ) {
        (Some("places"), Some(input), Some(output), Some(date)) => {
            geodata_import::places::write(Path::new(input), Path::new(output), date).map(|s| {
                format!(
                    "{} places, {} countries, {} bytes",
                    s.places, s.countries, s.bytes
                )
            })
        }
        (Some("countries"), Some(input), Some(output), _) => {
            geodata_import::countries::write(Path::new(input), Path::new(output))
                .map(|n| format!("{n} countries"))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(message) => {
            eprintln!("geodata-import: {message}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("geodata-import: {e}");
            ExitCode::FAILURE
        }
    }
}
