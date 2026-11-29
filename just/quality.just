# The one gate: formatter, clippy, tests, generated types and the UI checks; fixers run first.
[group('quality')]
q-check: q-lint q-types q-test app-check

# Edit loop: formatter and clippy on the Rust workspace, no tests. Not a substitute for q-check.
[group('quality')]
q-fast: rust-fmt rust-clippy

# Tests only (Rust workspace); no fixers.
[group('quality')]
q-test: rust-test

# Formatter and clippy with fixers (may rewrite files; review git diff).
[group('quality')]
q-lint: rust-fmt rust-clippy

# Type check (cargo check for the Rust workspace).
[group('quality')]
q-types: rust-check

# All prek hooks on every file.
[group('quality')]
q-hooks:
    prek run --all-files

# Bulwark static scan, public preset (Semgrep, osv, gitleaks, zizmor); needs `bulwark` on PATH and BULWARK_RULES set.
[group('quality')]
q-bulwark:
    BULWARK_SEMGREP="${BULWARK_SEMGREP:-uvx --from semgrep semgrep}" bulwark scan static . --rules "${BULWARK_RULES:?set BULWARK_RULES to the bulwark rules directory}" --preset public --fail-on medium
