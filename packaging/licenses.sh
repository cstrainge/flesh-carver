#!/bin/sh
# Lists the libraries in the downloads with their licenses, as those ask for, in
# target/staged/LIBRARIES.txt. Fails when one has a license that is not in licenses.toml.
# Needs cargo-about.
set -eu
cd "$(dirname "$0")/.."
mkdir -p target/staged
cargo about generate --locked -c packaging/licenses.toml -m crates/flesh-carver/Cargo.toml \
    packaging/licenses.hbs -o target/staged/LIBRARIES.txt
