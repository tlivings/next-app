#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
umask 077
run=$(mktemp -d "$PWD/headless.XXXXXXXX")
echo "Isolated run: $run"
uname -sm
rustc --version
cargo --version
(cd core && cargo test --locked)
(cd server && cargo test --locked && cargo tree --locked --prefix none >"$run/dependencies")
if grep -Eq '^(rune|wgpu)(-| )' "$run/dependencies"; then
    echo "Unexpected desktop dependency" >&2
    exit 1
fi
cargo build --locked --manifest-path core/Cargo.toml --example organization
cargo build --locked --manifest-path server/Cargo.toml
export GTD_DB="$run/tasks.db"
core/target/debug/examples/organization "$GTD_DB"
server/target/debug/gtd-server kitchen --register Trial --key-file "$run/trial.key" --write
printf '%s\n' '#!/bin/sh' 'set -eu' 'cd "$(dirname "$0")"' 'export GTD_DB="$PWD/tasks.db"' \
    'exec ../server/target/debug/gtd-server kitchen --key-file "$PWD/trial.key" --write' > "$run/serve"
chmod 700 "$run/serve"
echo "Launch over stdio: $run/serve"
