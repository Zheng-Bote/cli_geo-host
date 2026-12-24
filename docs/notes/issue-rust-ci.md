# chore: Rust-Prüfungen in der CI

## Intent

Die CI prüft bisher nur `sdd` und die Sicherheit der Abhängigkeiten. Format, `clippy` und Tests laufen nur lokal. Ein neuer Workflow führt sie bei jedem Pull Request und bei jedem Push auf `main` unter Linux und macOS aus.

## Feature slug

`rust-ci`, ohne PRD (kleine Änderung an der CI).

## Scope

`.github/workflows/rust.yml`, `docs/notes/**`.

## Acceptance criteria

- [ ] AC-1: Ein Pull Request startet `cargo fmt --check`, `cargo clippy -D warnings` und `cargo test` unter Linux und macOS.
- [ ] AC-2: Ein Fehler auf einem System bricht die Prüfung auf dem anderen nicht ab.

Nachweis ist der Lauf im Pull Request selbst; ein Test im Code ist dafür nicht möglich.

## Out of scope

Windows, Release-Builds und Zwischenspeicher für Abhängigkeiten.
