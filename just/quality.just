# The one gate: formatter, clippy, tests, generated types and the UI checks; fixers run first.
[group('quality')]
q-check: q-lint q-types q-test app-check q-release-test

# Which commits make a release: the cases of `app-release.sh changed`.
[group('quality')]
q-release-test:
    {{ justfile_directory() }}/scripts/app-release-test.sh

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

# Ommascan static scan, public preset (Semgrep, osv, gitleaks, zizmor); needs `ommascan` on PATH and OMMASCAN_RULES set.
[group('quality')]
q-ommascan:
    OMMASCAN_SEMGREP="${OMMASCAN_SEMGREP:-uvx --from semgrep semgrep}" ommascan scan static . --rules "${OMMASCAN_RULES:?set OMMASCAN_RULES to the ommascan rules directory}" --preset public --fail-on medium
