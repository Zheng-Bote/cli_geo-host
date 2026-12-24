use clap::Parser;
use flagged_thumbs::cli::Cli;
use flagged_thumbs::pipeline;
use std::process::ExitCode;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let code = if error.use_stderr() { 2 } else { 0 };
            let _ = error.print();
            return ExitCode::from(code);
        }
    };
    let settings = match cli.settings() {
        Ok(settings) => settings,
        Err(message) => {
            eprintln!("flagged_thumbs: {message}");
            return ExitCode::from(2);
        }
    };
    let mut on_photo = |outcome: &pipeline::PhotoOutcome| {
        if let Some(message) = &outcome.message {
            eprintln!("{message}");
        }
    };
    let report = match pipeline::run(&cli.input, &settings, &mut on_photo) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("flagged_thumbs: {error}");
            return ExitCode::from(2);
        }
    };
    if !settings.no_redact {
        eprintln!(
            "warning: redaction is not available yet; only JSON files are written (use --no-redact for thumbnails without redaction)"
        );
    }
    println!(
        "processed: {}, skipped: {}, failed: {}",
        report.processed, report.skipped, report.failed
    );
    if report.failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
