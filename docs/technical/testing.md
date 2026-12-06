# Tests

```
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo test -- --ignored   # known failures still to fix
node --test "scripts/*.test.mjs"
node scripts/check-docs.mjs
node scripts/check-headers.mjs
```

CI runs the Rust checks on Windows and Linux. Clippy warnings are shown but do not fail the run yet.
