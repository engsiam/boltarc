## What does this PR do?

<!-- One or two sentences. Link the issue: Fixes #123 -->

## How was it tested?

- [ ] `cargo test --workspace` passes
- [ ] `cargo clippy --workspace --all-targets` is clean
- [ ] `cargo fmt --all -- --check` passes
- [ ] `npm run build` passes (if UI changed)
- [ ] Manual check: <!-- what did you click / run? -->

## Safety checklist (extraction changes only)

- [ ] Path traversal still rejected before writing
- [ ] No archive symlinks created
- [ ] No overwrite without explicit flag
- [ ] New behaviour covered by a test in `crates/boltarc-core/tests/`
