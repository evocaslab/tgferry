# Install the prek git hook.
[group('setup')]
setup-hooks:
    prek install

# Read-only: are the tools there? Exit 1 when a required one is missing.
[group('setup')]
setup-check:
    scripts/needs.py check --context develop
