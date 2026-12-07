# Tests

```
cargo fmt --check
cargo clippy --all-targets
cargo test
node --test "scripts/*.test.mjs"
node scripts/check-docs.mjs
node scripts/check-headers.mjs
```

CI runs the Rust checks on Windows and Linux. Clippy warnings are shown but do not fail the run yet.

## Test files

- `tests/pixel_buffer.rs`: the store gives the same pixels as a plain buffer, with a large and a tiny RAM budget.
- `tests/history_tree.rs`: undo, redo and branches. Each branch is compared with a plain buffer after switching back and forth, also with a tiny budget. Also covers uncommitted edits, deleting branches and purge.
