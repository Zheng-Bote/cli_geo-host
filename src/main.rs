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
    if settings.weather && settings.offline {
        eprintln!("flagged_thumbs: --offline takes precedence over --weather");
    }
    let mut on_progress = |done: usize, total: usize, outcome: &pipeline::PhotoOutcome| {
        if settings.progress {
            let status_label = match outcome.status {
                pipeline::PhotoStatus::Processed => {
                    if settings.dry_run {
                        "dry-run"
                    } else {
                        "ok"
                    }
                }
                pipeline::PhotoStatus::Skipped => "skip",
                pipeline::PhotoStatus::Failed => "fail",
            };
            let display_name = outcome
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("?");
            eprintln!("[{done}/{total}] {status_label} {display_name}");
        }
        if let Some(message) = &outcome.message {
            eprintln!("{message}");
        }
    };
    let report = match pipeline::run_with_progress(&cli.input, &settings, &mut on_progress) {
        Ok(report) => report,
        Err(error) => {
            eprintln!("flagged_thumbs: {error}");
            return ExitCode::from(2);
        }
    };
    for notice in &report.notices {
        eprintln!("{notice}");
    }
    println!("{report}");
    if report.failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
