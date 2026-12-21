"""Owner-operated handoff to a reserved, SSH-authenticated Linux installation."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess as sp
import tempfile
from contextlib import closing


def write(path, value):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        f.write(json.dumps(value).encode())
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, path)
    fd = os.open(path.parent, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def remote(command, body=b""):
    return sp.check_output(["ssh", "-T", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes",
                            "--", args.host, f"set -eu; umask 077; cd ~/.local/share/next-{args.name}; "
                            f"export GTD_DB=current/data/main.db; {command}"], input=body, timeout=90)


def source(*command, data=None):
    return sp.check_output([args.binary, *command], env=dict(os.environ, GTD_DB=str(args.db)),
                           input=json.dumps(data).encode(), timeout=90)


def target(command, data=None):
    return json.loads(remote("current/gtd-sync handoff " + command, json.dumps(data).encode()))


def upload(path, dest):
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    remote(f"if ! test -e {dest}; then tmp=$(mktemp current/data/part.XXXXXXXX); "
           f"cat >$tmp; echo {digest} $tmp | sha256sum --check --status; sync $tmp; "
           f"ln $tmp {dest}; unlink $tmp; sync current/data; fi", data)


def verify(db):
    if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)] or db.execute("PRAGMA foreign_key_check").fetchone():
        raise RuntimeError("Database integrity check failed")


def backup(path, journal):
    directory = Path(tempfile.mkdtemp(prefix="backup-", dir=journal))
    for file in [path, Path(str(path) + ".agents")]:
        if file.is_file():
            with closing(sqlite3.connect(file.resolve().as_uri() + "?mode=ro", uri=True)) as src, \
                    closing(sqlite3.connect(directory / file.name)) as dest:
                src.backup(dest)
                verify(dest)
    keys = Path(str(path) + ".sync")
    if keys.is_dir():
        shutil.copytree(keys, directory / keys.name, symlinks=True)
    return directory


def standalone():
    info = json.loads(source("inspect"))
    if info["role"] != "active" or info["granted_devices"]:
        raise SystemExit("Transfer requires a standalone main library. Check existing pairings first.")
    if not info["open_projects"]:
        raise SystemExit("Create a project on the Mac for the Linux MCP service first.")
    return info["open_projects"]


def transfer():
    def read(name):
        return json.loads((journal / name).read_bytes())

    def record(name, step):
        if not (journal / name).exists():
            result = step()
            if args.interrupt_after == name:
                os._exit(75)
            write(journal / name, result)
        print(name, flush=True)
        return read(name)

    def freeze():
        directory = Path(tempfile.mkdtemp(dir=journal))
        offer = json.loads(source("handoff", "offer", directory, data=identity))
        return dict(directory=directory.name, offer=offer)

    def prepare():
        upload(directory / "replica.db", "current/data/replica.db")
        upload(directory / "staged.db", "current/data/main.db")
        return target("prepare current/data/replica.db", offer)

    config = json.loads(remote("cat config.json"))
    if not (journal / "binding").exists():
        if config["project"] not in {p["id"] for p in standalone()}:
            raise SystemExit("The reserved MCP project is not open on this Mac. Check the project ID.")
        remote("test ! -e current/data/main.db && test ! -e current/data/replica.db")
        print("Verified local backup", backup(args.db, journal), flush=True)
    identity = target("identity")
    binding = dict(host=args.host, name=args.name, db=str(args.db.resolve()), config=config, identity=identity)
    if record("binding", lambda: binding) != binding:
        raise RuntimeError("Installation changed")
    frozen = record("freeze", freeze)
    directory = journal / frozen["directory"]
    offer = frozen["offer"]
    ready = record("prepare", prepare)
    proof = record("release", lambda: json.loads(source("handoff", "release", data=ready)))
    route = record("activate", lambda: target("activate", [offer, proof]))
    remote(f"python3 -B tools/manage.py {args.name} start")
    endpoint = f'{config["ip"]}:{config["sync"]}'
    record("follow", lambda: source("handoff", "follow", endpoint, data=[offer, proof, route]).decode())
    print(source("once").decode().strip())
    local = json.loads(source("inspect"))
    main = json.loads(remote("current/gtd-sync inspect"))
    if (main["role"] != "active" or local["role"] != "replica"
            or any(main[k] != local[k] for k in ["library", "generation", "epoch"])):
        raise RuntimeError("Check device roles and library identity before reopening Next")
    report = local["replica"]
    if report["state"] != "ready" or any(report[k] for k in ["pending", "conflicts", "denied", "uncertain"]):
        raise RuntimeError("The Mac has unresolved changes. Check sync status before resuming work.")
    print("Linux is the main device. Reopen Next on your Mac.")


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser()
    parser.add_argument("--projects", action="store_true", help="List eligible Mac projects without moving anything")
    parser.add_argument("host", nargs="?", help="Verified SSH destination USER@HOST")
    parser.add_argument("name", nargs="?", default="main")
    parser.add_argument("binary", nargs="?", type=Path)
    parser.add_argument("db", nargs="?", type=Path)
    parser.add_argument("journal", nargs="?", type=Path)
    parser.add_argument("--interrupt-after", choices=["freeze", "prepare", "release", "activate", "follow"])
    args = parser.parse_args()
    if not args.projects and not args.host:
        parser.error("Use --projects or specify USER@HOST")
    if args.binary is None:
        args.db = Path(os.environ.get("GTD_DB", Path.home() / "Library/Application Support/GTD/tasks.sqlite3"))
        if Path(str(args.db) + ".sync/joined.selected").exists():
            parser.error("A joined library is selected. Check the current main device before transferring.")
        args.journal = Path(str(args.db) + ".handoff")
        sp.run(["cargo", "build", "--locked", "--release", "--manifest-path", "sync/Cargo.toml",
                "--target-dir", "sync/target"], check=True)
        args.binary = Path("sync/target/release/gtd-sync")
    elif not args.db or not args.journal:
        parser.error("Supply binary, database and journal together")
    if not re.fullmatch("[a-zA-Z0-9_-]+", args.name) or not args.db.is_file():
        parser.error("Use a simple installation name and existing database")
    if args.projects:
        for project in standalone():
            print(project["id"], project["name"])
        raise SystemExit(0)
    journal = args.journal.resolve()
    journal.mkdir(exist_ok=True)
    if journal.stat().st_mode & 0o077:
        parser.error("Use a private journal directory")
    with (journal / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with closing(sqlite3.connect(args.db.resolve().as_uri()+"?mode=ro",uri=True)) as db:
            verify(db)
        transfer()
