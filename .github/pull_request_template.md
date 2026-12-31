## Summary

<!-- What problem does this solve, and why is this approach appropriate? -->

## Changes

<!-- Bullet the main changes made in this pull request. -->

-

## Testing

<!-- List the commands you ran and any manual verification. -->

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --all-targets --locked`
- [ ] `cd ruby/talon-pipeline && for f in test/*_test.rb; do bundle exec ruby "$f"; done` (if pipeline changed)
- [ ] `cd ruby/talon-script && for f in test/*_test.rb; do bundle exec ruby "$f"; done` (if control script changed)
- [ ] `cd node/talon-proto-lab && npm test` (if proto-lab changed)

## Checklist

- [ ] The change is focused and does not include unrelated edits or generated artifacts.
- [ ] Tests and documentation were added or updated where needed.
- [ ] `.talon` format changes update the Ruby encoder, Rust parser, tests, and fixtures together (if applicable).
- [ ] No secrets, tokens, private logs, or incompatible third-party material are included.
- [ ] License notices and attribution requirements in `LICENSE` are preserved.
