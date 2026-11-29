# Recipes for tgferry. `just` lists them; modules in just/<module>.just (prefix -> group -> module):
# q- quality, rust- Rust tooling, app- the Tauri + Vue app, setup- machine setup.
# Vocabulary follows HQ practices/just-recipe-vocabulary.md.

import 'just/quality.just'
import 'just/rust.just'
import 'just/setup.just'
import 'just/app.just'

# List of all commands
[private]
@default:
    just --list --unsorted --justfile {{ justfile() }}
