"""Pair a simulator through Mac Settings with a disposable Linux authority."""

import argparse
from contextlib import closing, contextmanager
import json
import os
from pathlib import Path
import select
import socket
import socketserver
import sqlite3
import subprocess as sp
import tempfile
import threading
import time
import uuid

from check import APP, BUNDLE, ROOT, build, launch, run_phase, simctl

IMAGE = "rust:1.93-slim-bookworm"
LINUX = ROOT / "ios/build/linux"
CLI = ROOT / "sync/target/debug/gtd-sync"


def prepare_authority():
    sp.run(["cargo", "build", "--locked"], cwd=ROOT / "sync", check=True)
    vendor = ROOT / "sync/target/ios-vendor"
    if not vendor.exists() or vendor.stat().st_mtime < (ROOT / "sync/Cargo.lock").stat().st_mtime:
        sp.run(["cargo", "vendor", "--locked", "-q", "target/ios-vendor"], cwd=ROOT / "sync", check=True)
    args = ["docker", "run", "--rm", "--network", "none"]
    for path in ("core/src", "core/Cargo.toml", "sync/src", "sync/ios.rs", "sync/examples", "sync/Cargo.toml", "sync/Cargo.lock"):
        args.extend(["-v", f"{ROOT / path}:/{path}:ro"])
    sp.run([*args, "-v", f"{ROOT}/sync/target/ios-vendor:/vendor:ro", "-v", f"{LINUX}:/target",
            "-w", "/sync", IMAGE, "cargo", "build", "--locked", "--offline", "--bin", "gtd-sync",
            "--target-dir", "/target", "--config", 'source.crates-io.replace-with="vendor"',
            "--config", 'source.vendor.directory="/vendor"'], check=True)


def prepare(device):
    sp.run(["xcrun", "simctl", "bootstatus", device, "-b"], check=True, timeout=180)
    build()
    simctl("install", device, APP)
    prepare_authority()
    return Path(simctl("get_app_container", device, BUNDLE, "data")) / "Library/Application Support"


def desktop(root, name):
    return sp.Popen(["cargo", "test", "--locked", "--bin", "gtd", "iphone_" + name, "--", "--ignored"],
                    cwd=ROOT / "desktop", env=dict(os.environ, GTD_TRIAL_DIR=str(root)))


def mac(root, *args, data=None):
    return sp.check_output([CLI, *args], env=dict(os.environ, GTD_DB=str(root / "mac.db")),
                           input=data, text=True, timeout=20).strip()


def query(db, sql, *args):
    with closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as conn:
        return conn.execute(sql, args).fetchall()


@contextmanager
def authority(root):
    data = root / "linux"
    data.mkdir(mode=0o700)
    assert desktop(data, "seed").wait(timeout=120) == 0
    container = sp.check_output([
        "docker", "run", "--rm", "-d", "-p", "127.0.0.1::4141",
        "-v", f"{data}:/data", "-v", f"{LINUX}/debug/gtd-sync:/sync:ro",
        "-e", "GTD_DB=/data/main.db", IMAGE, "/sync", "serve", "0.0.0.0:4141",
    ], text=True).strip()

    def main(*args):
        return sp.check_output(["docker", "exec", container, "/sync", *args], text=True, timeout=15).strip()

    try:
        port = sp.check_output(["docker", "port", container, "4141/tcp"], text=True)
        yield main, int(port.strip().split(":")[-1])
    finally:
        sp.run(["docker", "stop", "-t", "1", container], check=True, stdout=sp.DEVNULL)


class Link(socketserver.BaseRequestHandler):
    """Forward opaque TCP bytes, optionally cutting the return path at a durable boundary."""

    def handle(self):
        self.server.connections += 1
        if self.server.reject_next:
            self.server.reject_next = False
            return
        if self.server.offline:
            return
        try:
            with socket.create_connection(("127.0.0.1", self.server.port), timeout=6) as upstream:
                handshake = True
                while True:
                    ready, _, _ = select.select([self.request, upstream], [], [], 10)
                    if not ready:
                        return
                    for source in ready:
                        data = source.recv(65536)
                        if not data:
                            return
                        if source is upstream:
                            if not handshake and self.server.race:
                                directory = self.server.race
                                self.server.race = None
                                (directory / "pulling").touch()
                                deadline = time.monotonic() + 4
                                while not (directory / "saved").exists():
                                    if time.monotonic() > deadline:
                                        return
                                    time.sleep(0.01)
                            handshake = False
                            if self.server.cut and self.server.cut():
                                self.server.blocked.set()
                                self.server.release.wait(10)
                                return
                            self.request.sendall(data)
                        else:
                            upstream.sendall(data)
        except ConnectionError:
            return


@contextmanager
def network(port):
    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Link) as server:
        server.port = port
        server.cut = None
        server.offline = False
        server.reject_next = False
        server.connections = 0
        server.race = None
        server.blocked = threading.Event()
        server.release = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield server
        finally:
            server.release.set()
            server.shutdown()


def interrupt(device, root, link, action, condition):
    link.blocked.clear()
    link.release.clear()
    link.cut = condition
    try:
        launch(device, root, "sync-" + action)
        assert link.blocked.wait(15), action
        simctl("terminate", device, BUNDLE)
    finally:
        link.cut = None
        link.release.set()
    print("PASS terminated before reply", action, flush=True)


def pair(device, phone, root, main, endpoint, scope):
    rendered = root / "rendered"
    rendered.unlink(missing_ok=True)
    ticket = root / "project-ticket"
    if scope == "project":
        main("invite", "kitchen", endpoint)
        ticket.write_bytes((root / "linux/main.db.sync/invite.json").read_bytes())
    else:
        ticket.unlink(missing_ok=True)
    proc = desktop(root, "invitation")
    try:
        deadline = time.monotonic() + 90
        while not rendered.exists():
            assert proc.poll() is None and time.monotonic() < deadline, "Mac did not render the QR"
            time.sleep(0.1)
        (root / "qr.rgba").replace(phone / "qr.rgba")
        run_phase(device, phone, "sync-claim")
        peer = (phone / "peer").read_text()
        state = json.loads((phone / "joined/replica.db.sync/state").read_bytes())
        mac_state = json.loads((root / "mac.db.sync/state").read_bytes())
        assert state["identity"] == {"public": list(bytes.fromhex(peer))}
        assert not (phone / "replay/replica.db").exists()
        assert json.loads((phone / "replay/replica.db.sync/state").read_bytes())["remote"] is None
        assert state["remote"] == dict(mac_state["remote"], project="kitchen" if scope == "project" else "")
        assert state["identity"]["public"] != mac_state["identity"]["public"]
        run_phase(device, phone, "sync-waiting")
        if scope == "project":
            assert main("pending") == peer + " kitchen"
            main("approve", peer)
        else:
            (root / "phone-code").write_text((phone / "code").read_text())
        assert proc.wait(timeout=30) == 0
        return peer
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def verify(db, scope, title):
    assert query(db, "PRAGMA integrity_check") == [("ok",)]
    assert query(db, "SELECT title FROM tasks WHERE id=?", scope) == [(title,)], db.name
    notes = query(db, "SELECT task_id,body,actor FROM note_history WHERE id=?", "note-" + scope)
    assert notes == [(scope, "From iPhone", "local-owner")], notes


def exercise(device, phone, root, main, link, scope, endpoint):
    phone.mkdir(parents=True)
    peer = pair(device, phone, root, main, endpoint, scope)
    directory = phone / "joined"
    db = directory / "replica.db"
    original = root / "linux/main.db"
    selected = directory / "selected"

    def phase(name):
        marker = phone / f"sync-{name}.ok"
        marker.unlink(missing_ok=True)
        run_phase(device, phone, "sync-" + name)

    stage = directory / "replica.db.sync/bootstrap.db"
    interrupt(device, phone, link, "bootstrap", stage.exists)
    assert not db.exists() and not selected.exists()
    phase("bootstrap")
    assert db.exists() and not selected.exists() and not stage.exists()
    phase("select")
    assert selected.read_text() == "replica.db"
    assert bool(query(db, "SELECT id FROM notes WHERE id='private'")) == (scope == "owner")
    assert bool(query(db, "SELECT id FROM projects WHERE id='other'")) == (scope == "owner")
    link.offline = True
    phase("offline")
    phase("queue")
    verify(db, scope, scope)
    assert not query(original, "SELECT id FROM tasks WHERE id=?", scope)
    link.offline = False
    interrupt(device, phone, link, "sync", lambda: bool(query(original, "SELECT id FROM tasks WHERE id=?", scope)))
    phase("sync")
    mac(root, "once")
    for path in (db, original, root / "mac.db"):
        verify(path, scope, scope)
    created = query(original, "SELECT operation_id FROM changes WHERE task_id=? AND kind='CaptureTask'", scope)
    assert len(created) == 1, created
    operation = created[0][0]
    if scope == "project":
        operation = json.loads(operation)["operation_id"]
    assert operation == "save-" + scope
    for op in ("save-" + scope, "append-" + scope):
        assert query(original, "SELECT count(*) FROM receipts WHERE json_extract(key,'$.operation_id')=?", op) == [(1,)]
    phase("diverge")
    main("rename", scope, scope, "Remote")
    phase("conflict")
    phase("resolve")
    phase("sync")
    mac(root, "once")
    for path in (db, original, root / "mac.db"):
        verify(path, scope, "Remote" if scope == "project" else "Reviewed")
        assert query(path, "SELECT id FROM tasks WHERE id=?", "extra-" + scope)
    assert all("Settled" in json.loads(body)["status"] for body, in query(db, "SELECT body FROM sync_queue"))
    link.race = directory
    phase("race")
    late = "late-" + scope
    assert not query(original, "SELECT 1 FROM tasks WHERE id=?", late)
    phase("sync")
    assert query(original, "SELECT 1 FROM tasks WHERE id=?", late) == [(1,)]
    if scope == "project":
        main("revoke", peer)
    else:
        main("owner", "revoke", peer)
    phase("revoked")
    assert not selected.exists()
    print("PASS", scope, "pairing, scope, recovery, convergence, conflict resolution and revocation", flush=True)


def run(device, scopes):
    support = prepare(device)
    with tempfile.TemporaryDirectory(prefix="next-ios-") as temp:
        root = Path(temp)
        with authority(root) as (main, port), network(port) as link:
            endpoint = f"127.0.0.1:{link.server_address[1]}"
            initial = json.loads(main("inspect"))
            invite = next(line for line in main("owner", "invite", endpoint).splitlines() if line.startswith("{"))
            peer = mac(root, "join", "", data=invite)
            main("owner", "approve", peer[:12])
            mac(root, "once")
            for scope in scopes:
                exercise(device, support / str(uuid.uuid4()), root, main, link, scope, endpoint)
            final = json.loads(main("inspect"))
            assert all(initial[k] == final[k] for k in ("library", "role", "generation", "epoch"))
            assert main("owner", "list") == peer
            print("PASS Linux remains authority, Mac remains an owner replica")


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device")
    parser.add_argument("--scope", choices=["project", "owner"])
    args = parser.parse_args()
    run(args.device, [args.scope] if args.scope else ["project", "owner"])
