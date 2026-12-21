#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
host=${1:?Provide the SSH destination}
shift
mkdir -p server/target/client
out=$(mktemp -d "$PWD/server/target/trial.XXXXXXXX")
sh server/source-bundle.sh > "$out/source.tar.gz"
set -- -T -o BatchMode=yes -o StrictHostKeyChecking=yes "$@" "$host"
ssh "$@" 'set -eu
umask 077
export PATH="$HOME/.cargo/bin:$PATH"
root=$(mktemp -d "$HOME/gtd-trial.XXXXXXXX")
echo "Source directory: $root"
cd "$root"
tar xzf -
sh server/headless-check.sh' < "$out/source.tar.gz" > "$out/build.log" || {
    tail -20 "$out/build.log" >&2
    exit 1
}
tail -8 "$out/build.log"
launcher=$(sed -n 's/^Launch over stdio: //p' "$out/build.log")
printf '%s\n' "$launcher" | grep -Eq '^/[a-zA-Z0-9_./-]+/gtd-trial\.[A-Za-z0-9]+/headless\.[A-Za-z0-9]+/serve$'
npm install --prefix server/target/client --no-audit --no-fund --ignore-scripts --save-exact @modelcontextprotocol/sdk@1.32.2
cp server/trial.mjs server/target/client/
node server/target/client/trial.mjs /usr/bin/ssh "$@" "$launcher"
