# forscore-cli

Rust CLI for managing forScore iPad app metadata via its SQLite database.

## Build and check

```
cargo build --release
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

CI runs the last three on each pull request. `Cargo.lock` is in the repo; commit its changes.
For a new version, change it in `Cargo.toml`, run `cargo build`, and commit `Cargo.lock` too, or
CI fails.

## Structure

- `src/cli.rs` - clap command definitions
- `src/commands/` - command handlers
- `src/db.rs` - SQLite database access and entity numbers
- `src/itm.rs`, `src/setlist_sync.rs` - sync files (`.itm`, `.set`)
- `src/models/` - data structures and queries
  - `key.rs` - key codes
  - `scale.rs` - rating and difficulty
  - `suspect.rs` - finds values that old versions stored wrong (keys: 2.6.0 and older; ratings and
    difficulties: 2.7.0 and older)
- `tests/cli.rs` - runs the program against invented libraries
- `tests/fingerprints/` - database schema of forScore, also used by the tests
- `CHANGELOG.md` - release notes; add user-visible changes under "Unreleased"

## Database facts

- `ZITEM.ZKEY` is note (1-7 = C-B), accidental (0 flat, 1 natural, 2 sharp), mode (0 major,
  1 minor). 110 = C Major, 421 = F# Minor, 700 = Bb Major.
- `ZITEM.ZRATING` and `ZITEM.ZDIFFICULTY` hold the ID of a `ZMETA` row, not the number. The sync
  files hold the number.
- Each type in `ZMETA` has its own column: composer `ZVALUE`, difficulty `ZVALUE1` (1-3), genre
  `ZVALUE2`, tag (keyword) `ZVALUE3`, label `ZVALUE4`, rating `ZVALUE5` (1-5).
- All `ZMETA` types share the key counter `Z_MAX` in `Z_PRIMARYKEY` (`Z_ENT` 9).

## Rules

- Never run a command that writes against a real library in a test. Tests set their own `HOME`.
- Check all values before the first write, and write in one transaction.
- If it is not confirmed how forScore stores something, refuse it with a clear error.
- With `--json`, print only JSON to stdout, and keep all fields (`null` or `[]` if empty).
