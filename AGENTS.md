Tests may delete only inside temporary folders they create. NEVER run cleanup against my real files!

## Agent skills

### Issue tracker

Issues and specs are stored under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the default five triage role strings in issue files. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: glossary in `CONTEXT.md`, settled behaviour in `docs/design.md`, and decision status in `docs/declutterer-v2-decisions.md`. See `docs/agents/domain.md`.

## Before opening a pull request

Run `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --locked`; CI runs both on Windows.
