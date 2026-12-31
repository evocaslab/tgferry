# Install the prek git hook.
[group('setup')]
setup-hooks:
    prek install

# Read-only: are the tools there? Exit 1 when a required one is missing.
[group('setup')]
setup-check:
    uvx --from evocaslab-needs==0.1.2 needs check --context develop
