# Contributing to Talon

Thanks for your interest in improving Talon. This project is in early development, so focused changes with clear tests and documentation are especially valuable.

## Before you start

- For large features, refactors, or `.talon` format changes, open an issue first so the approach can be discussed.
- Read [SECURITY.md](SECURITY.md) before reporting anything security-related. Do not open public issues for vulnerabilities.
- Talon is distributed under the source-available [LICENSE](LICENSE), not an OSI-approved open-source license. By submitting a contribution, you confirm that you have the right to submit it and agree that it may be distributed as part of Talon under `LICENSE`.
- Do not add third-party code or dependencies unless their license is compatible with Talon's license and the change is justified.

## Development setup

Requirements:

- Rust stable with `rustfmt` and `clippy` (the repository pins stable in `rust-toolchain.toml`)
- Ruby 4.0.7 with Bundler 4 for the asset pipeline
- Node.js is optional and only needed for the `npm run ...` shortcuts

```bash
git clone https://github.com/KarpiskoJedne/Talon.git
cd Talon
cargo build --locked
cd talon-pipeline && bundle install
```

## Making changes

1. Create a focused branch from `main`.
2. Keep changes small and scoped. Avoid unrelated formatting or refactors.
3. Add or update tests for the behavior you change.
4. Update documentation when commands, configuration, layout, or behavior changes.
5. Run the relevant checks before opening a pull request.

### Required checks

```bash
# From the repository root
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked

# Ruby pipeline
cd talon-pipeline
ruby -c compiler.rb
bundle exec ruby test/compiler_test.rb
```

With Node.js installed, `npm run lint` and `npm run test` run these checks as shortcuts. Pipeline tests must not call Mojang or any external network service.

### `.talon` format changes

Changes to the binary asset format must update all of the following in the same pull request:

- `talon-pipeline/compiler.rb` encoder
- `talon-core/src/assets.rs` parser
- Rust and Ruby tests
- Regenerated tracked fixtures under `talon-core/assets/` when applicable
- Format documentation in `README.md` and `AGENTS.md`

### Release versioning

Do not bump `talon-core`'s version in a pull request unless a maintainer asks for it. Merging a version bump to `main` triggers the automatic release workflow.

## Pull requests

- Fill out the pull request template.
- Link the related issue when one exists.
- Describe what changed, why, and how it was tested.
- Keep pull requests free of secrets, private logs, generated build output, and unrelated files.
- Make sure CI passes. Maintainers may ask for changes before merging.

## Reporting bugs and requesting features

Use the GitHub issue forms. Include the affected component (`talon-core`, `talon-pipeline`, CI/release, or documentation), steps to reproduce, expected and actual behavior, and relevant logs with secrets removed.
