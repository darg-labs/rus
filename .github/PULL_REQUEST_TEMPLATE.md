<!--
Thank you for contributing to rus! Please walk this checklist before review.
-->

## Summary

<!-- 1–3 sentences. What does this PR change? -->

## Crate(s) touched

<!-- List the rus-* crates this PR modifies. -->

## Review checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace --lib` passes
- [ ] Public API changes are reflected in the crate's `README.md`
- [ ] Doc comments added / updated for any new public items
- [ ] If this is a breaking change, it's called out in the PR title (`[breaking]`)
