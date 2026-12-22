#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
export COPYFILE_DISABLE=1
tar --format=ustar -czf - core/Cargo.toml core/Cargo.lock core/src/*.rs core/src/*/*.rs core/src/*.sql core/tests/*.rs core/examples/*.rs \
    sync/Cargo.toml sync/Cargo.lock sync/src/*.rs sync/ios.rs sync/examples/*.rs sync/examples/ios_client/*.rs sync/README.md sync/architecture.html sync/architecture.png sync/handoff_test.py sync/trial.py sync/qr_decode.py \
    server/apns-probe.mjs server/apns-probe.test.mjs \
    server/Cargo.toml server/Cargo.lock server/README.md server/accept.py server/src/*.rs server/tests/*.rs server/linux/*.py server/linux/README.md server/headless-check.sh
