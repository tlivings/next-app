#!/bin/sh
set -eu
cd "$(dirname "$0")"
export GTD_DB="${GTD_DB:-$HOME/Library/Application Support/GTD/tasks.sqlite3}"
exec target/debug/gtd-server "$(cat ../.gtd-project)" "$@"
