cargo := 'env PATH="$HOME/.cargo/bin:$PATH" cargo'
# Relative paths: recipes run in the justfile folder, and an absolute Windows path breaks under Git Bash.
rust_dir := 'rust'

# Format the Rust workspace.
[group('rust')]
rust-fmt:
    cd {{ rust_dir }} && {{ cargo }} fmt --all

# cargo check, whole workspace (or -p <crate> via args).
[group('rust')]
rust-check *args:
    cd {{ rust_dir }} && {{ cargo }} check --workspace --all-targets {{ args }}

# Clippy with warnings as errors, including the optional `mtproto` feature.
[group('rust')]
rust-clippy *args:
    cd {{ rust_dir }} && {{ cargo }} clippy --workspace --all-targets --all-features {{ args }} -- -D warnings

# Rust tests: nextest when installed, else cargo test; the core with `mtproto` (no network); then doc tests.
[group('rust')]
rust-test *args:
    cd {{ rust_dir }} && { {{ cargo }} nextest --version >/dev/null 2>&1 && {{ cargo }} nextest run --no-fail-fast --workspace {{ args }} || {{ cargo }} test --no-fail-fast --workspace {{ args }}; } && {{ cargo }} test -p evocaslab-tgferry-core --features mtproto --lib && {{ cargo }} test --doc --workspace

# rustdoc as a check.
[group('rust')]
rust-doc:
    cd {{ rust_dir }} && RUSTDOCFLAGS="-D warnings" {{ cargo }} doc --workspace --no-deps --all-features

# Advisories, licenses, bans (needs network; CI / weekly, not per commit).
[group('rust')]
rust-deny:
    cd {{ rust_dir }} && {{ cargo }} deny check

# Run the CLI, for example `just rust-cli list --demo`.
[group('rust')]
rust-cli *args:
    cd {{ rust_dir }} && {{ cargo }} run -q -p evocaslab-tgferry-cli -- {{ args }}
