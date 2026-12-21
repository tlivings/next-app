"""Exercise the two independent CLI installations with disposable databases."""
import json
import os
from pathlib import Path
import socket
import secrets
import signal
import uuid
import sqlite3
import subprocess as sp
import sys
import tempfile


def run(db, *args, data=None, denied=False):
    p = sp.run([binary, *args], env=dict(os.environ, GTD_DB=str(db)), text=True,
               input=json.dumps(data), stdout=sp.PIPE, stderr=sp.PIPE, timeout=15)
    if (p.returncode == 0) == denied:
        raise RuntimeError((args, p.stderr, p.stdout))
    return p.stdout


def hand(db, *args, **kw):
    out = run(db, "handoff", *args, **kw)
    return json.loads(out) if out and not kw.get("denied") else None


def check(db, role):
    info = json.loads(run(db, "inspect"))
    assert info["role"] == role
    assert (info["replica"] is not None) == (role == "replica")
    with sqlite3.connect(db) as con:
        identity = con.execute("SELECT library,generation,epoch,role FROM host").fetchone()
        assert identity == tuple(info[key] for key in ("library", "generation", "epoch", "role"))
        assert con.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        assert not con.execute("PRAGMA foreign_key_check").fetchall()


def interrupt(db, sig):
    watcher = sp.Popen([binary, "watch"], env=dict(os.environ, GTD_DB=str(db)), stdout=sp.PIPE, text=True)
    try:
        assert "pending: 0" in watcher.stdout.readline()
        watcher.send_signal(signal.SIGSTOP)
        os.waitpid(watcher.pid, os.WUNTRACED)
        run(db, "note", "first", str(uuid.uuid4()))
        watcher.send_signal(sig)
        if sig != signal.SIGKILL:
            watcher.send_signal(signal.SIGCONT)
        out, _ = watcher.communicate(timeout=6)
        if sig == signal.SIGKILL:
            assert "pending: 1" in run(db, "status")
            assert "pending: 0" in run(db, "once")
        else:
            assert watcher.returncode == 0 and "pending: 0" in out
    finally:
        if watcher.poll() is None:
            watcher.kill()
            watcher.wait()


def agent_note(server, env):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "server/linux"))
    from probe import Client
    proc = sp.Popen(server + ["--http", "0"], env=env, stderr=sp.PIPE, text=True)
    try:
        port = int(proc.stderr.readline().split(":")[-1].split("/")[0])
        api = Client(port, env["GTD_MCP_TOKEN"]).start()
        result = api.call("append_note", task_id="first", operation_id=str(uuid.uuid4()), body="From Mac")
        assert result["status"] == "pending", result
    finally:
        proc.terminate()
        proc.wait()


def exercise(root):
    a, b = root / "mac", root / "staged.db"
    run(a, "inspect", denied=True)
    assert not a.exists() and not Path(str(a) + ".sync").exists()
    run(a, "init", "p", "Project")
    info = json.loads(run(a, "inspect"))
    assert info["granted_devices"] == 0
    assert info["open_projects"] == [{"id":"p", "name":"Project"}]
    run(a, "capture", "p", "first", "First")
    env = dict(os.environ, GTD_DB=str(a), GTD_MCP_TOKEN=secrets.token_hex(32))
    agent = [sys.argv[2], "p", "--key-file", root / "agent.key", "--write"]
    sp.run(agent + ["--register", "Macbot"], env=env, check=True)
    identity = hand(b, "identity")
    early = root / "early"
    early.mkdir()
    hand(a, "offer", early, data=identity)
    check(a,"frozen")
    hand(a,"cancel")
    check(a,"active")
    offer = hand(a,"offer",root,data=identity)
    ready = hand(b,"prepare",root / "replica.db",data=offer)
    assert ready == hand(b,"prepare",root / "replica.db",data=offer)
    hand(b,"activate",data=[offer,ready],denied=True)
    proof = hand(a,"release",data=ready)
    check(a,"released")
    check(b,"prepared")
    hand(a,"cancel",denied=True)
    assert proof == hand(a,"release",data=ready)
    route = hand(b,"activate",data=[offer,proof])
    assert route == hand(b,"activate",data=[offer,proof])
    check(b,"active")
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        endpoint = "127.0.0.1:" + str(s.getsockname()[1])
    for _ in range(2):
        hand(a,"follow",endpoint,data=[offer,proof,route])
    check(a,"replica")
    server = sp.Popen([binary,"serve",endpoint],env=dict(os.environ,GTD_DB=str(b)),stdout=sp.PIPE)
    try:
        assert server.stdout.readline()
        run(a,"once")
        run(a,"capture","p","second","Second")
        run(a,"once")
        run(b,"capture","p","third","Third")
        run(a,"once")
        assert run(a,"list")==run(b,"list") and len(run(a,"list").splitlines())==3
        interrupt(a, signal.SIGTERM)
        interrupt(a, signal.SIGKILL)
        agent_note(agent, env)
        assert "pending: 0" in run(a, "once")
        for path in (a, b):
            with sqlite3.connect(path) as db:
                assert db.execute("SELECT count(*) FROM notes").fetchone() == (3,)
                assert db.execute("SELECT author_handle FROM note_history WHERE body='From Mac'").fetchone() == ("macbot",)
        check(a,"replica")
    finally:
        server.terminate()
        server.wait()


if __name__ == "__main__":
    binary = sys.argv[1]
    with tempfile.TemporaryDirectory() as d:
        exercise(Path(d))
