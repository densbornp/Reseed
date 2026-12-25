#!/usr/bin/env bash
# Takes the screenshots in docs/screenshots. They show made-up programs
# (crates/reseed-app/src/mock.rs), nothing from this computer.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked -p reseed --features screenshot
mkdir -p docs/screenshots

shot() { # name scene theme
  TZ=UTC RESEED_MOCK=1 RESEED_SCENE="$2" RESEED_THEME="$3" \
    RESEED_SCREENSHOT="docs/screenshots/$1.png" timeout 60 target/release/reseed
}
shot installed main light
shot installed-dark main dark
shot restore restore light
shot review review light
shot shell shell light
