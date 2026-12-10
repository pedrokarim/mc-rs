#!/bin/sh
# Lance MC-RS depuis son dossier : server.toml, worlds/ et logs/ sont créés ici.
cd "$(dirname "$0")" || exit 1
export RUST_BACKTRACE=1
exec ./mc-rs-server "$@"
