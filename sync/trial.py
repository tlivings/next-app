"""Run with no arguments for loopback, or HOST REMOTE_BINARY BIND_IP for a second machine."""
import json
import os
from pathlib import Path
import shlex
import sqlite3
import subprocess as sp
import sys
import tempfile
import time
from uuid import uuid4

binary = str(Path(__file__).resolve().parent / "target/debug/gtd-sync")
remote = len(sys.argv) > 1
ssh = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", sys.argv[1]] if remote else []
address = sys.argv[3] if remote else "127.0.0.1"
root = Path(tempfile.mkdtemp(prefix="gtd-sync-"))
other = sp.check_output(ssh + ['mktemp -d "$HOME/gtd-pair.XXXXXXXX"'], text=True).strip() if remote else str(root)
print("Isolated stores", root, other, flush=True)


def command(side, *args):
    if side == "b" and remote:
        return ssh + ["exec " + shlex.join(["env", "GTD_DB=" + other + "/b.db", sys.argv[2], *args])]
    return ["env", "GTD_DB=" + str(root / (side + ".db")), binary, *args]


def run(side, *args, data=None, reject=False):
    result = sp.run(command(side, *args), input=data, capture_output=True, timeout=20)
    if reject:
        assert result.returncode not in (0, 255), (args, result.returncode)
    elif result.returncode:
        raise RuntimeError((side, args, result.stderr.decode()))
    return result.stdout.decode().strip()


def wait_for(side, command_name, fragment):
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        result = run(side, command_name)
        if fragment in result:
            return
        time.sleep(0.35)
    raise RuntimeError((command_name, result, fragment))


def serve(addr):
    proc = sp.Popen(command("a", "serve", addr), stdout=sp.PIPE, text=True)
    line = proc.stdout.readline()
    assert line.startswith("Listening on "), line
    return proc, line.strip().split()[-1]


def stop(proc):
    if proc and proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=10)


def server(side, *args, keyed=True):
    on_box = side == "b" and remote
    home = Path(other) if on_box else root
    exe = Path(sys.argv[2] if on_box else binary).parents[3] / "server/target/debug/gtd-server"
    cmd = ["env", "GTD_DB=" + str(home / (side + ".db")), str(exe), "kitchen", "--write", *args]
    if keyed:
        cmd.extend(["--key-file", str(home / (side + ".key"))])
    return ssh + ["exec " + shlex.join(cmd)] if on_box else cmd


def mcp(side, name, **args):
    with sp.Popen(server(side), stdin=sp.PIPE, stdout=sp.PIPE, text=True) as proc:
        def send(method, params, number=None):
            msg = {"jsonrpc": "2.0", "method": method, "params": params}
            if number:
                msg["id"] = number
            print(json.dumps(msg), file=proc.stdin, flush=True)
            if number:
                response = json.loads(proc.stdout.readline())
                assert response["id"] == number and "result" in response, response
                return response["result"]

        send("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                            "clientInfo": {"name": side, "version": "1"}}, 1)
        send("notifications/initialized", {})
        result = send("tools/call", {"name": name, "arguments": args}, 2)
        assert not result.get("isError"), (side, name, result)
        return result["structuredContent"]


def write(side, name, **args):
    result = mcp(side, name, operation_id=str(uuid4()), **args)
    assert result["status"] == ("accepted" if side == "a" else "pending"), result
    return result


def trial():
    run("a", "init", "kitchen", "Kitchen")
    sp.run(server("a", "--register", "Macbot"), check=True)
    listener, endpoint = serve(address + ":0")
    watcher = None
    try:
        run("a", "invite", "kitchen", endpoint)
        invitation = root / "a.db.sync/invite.json"
        assert not invitation.with_suffix(".svg").exists()
        if os.environ.get("GTD_QR_DECODER"):
            run("a", "invite", "kitchen", endpoint, "--qr")
        payload = invitation.read_bytes()
        if os.environ.get("GTD_QR_DECODER"):
            decoded = sp.check_output([sys.executable, os.environ["GTD_QR_DECODER"], invitation.with_suffix(".svg")])
            assert decoded == payload
            payload = decoded
            print("Independent decoder matched the QR payload", flush=True)
        run("a", "join", "kitchen", data=payload, reject=True)
        invalid = json.loads(payload)
        invalid["secret"] = "invalid"
        run("c", "join", "kitchen", data=json.dumps(invalid).encode(), reject=True)
        run("c", "join", "private", data=payload, reject=True)
        wrong = json.loads(payload)
        wrong["host"]["public"][0] ^= 1
        run("c", "join", "kitchen", data=json.dumps(wrong).encode(), reject=True)
        peer = run("b", "join", "kitchen", data=payload)
        assert len(peer) == 64 and run("a", "pending") == peer + " kitchen"
        assert not invitation.exists() and not invitation.with_suffix(".svg").exists()
        run("c", "join", "kitchen", data=payload, reject=True)
        run("b", "once", reject=True)
        run("a", "approve", "wrong", reject=True)
        run("a", "approve", peer, "--agent", "boxbot")
        run("a", "approve", peer, reject=True)
        print("Verified pinned identity, project, one-use invitation and both approvals", flush=True)
        door = write("a", "capture_task", title="Measure", next=False, assigned_to="Boxbot")["task_id"]
        run("b", "once")
        assert sp.run(server("b", keyed=False), input=b"").returncode == 1
        assert sp.run(server("b", "--register", "Macbot")).returncode == 1
        sp.run(server("b", "--register", "Boxbot"), check=True)
        task, = mcp("b", "list_tasks", assigned_to="me")["tasks"]
        assert task["task_id"] == door and task["title"] == "Measure"
        stop(listener)
        for side, title in [("b", "Linux draft"), ("a", "Mac edit")]:
            assert mcp(side, "get_task", task_id=door)["task"]["title"] == "Measure"
            write(side, "rename_task", task_id=door, expected="Measure", title=title)
        glass = write("b", "capture_task", title="Offline", next=False)["task_id"]
        note = dict(task_id=glass, operation_id=str(uuid4()), body="@macbot 37 inches", sources=[])
        for _ in range(2):
            assert mcp("b", "append_note", **note)["status"] == "pending"
        assert "pending: 3" in run("b", "status")
        run("a", "capture", "kitchen", "tile", "Mac only")
        watcher = sp.Popen(command("b", "watch"))
        time.sleep(1)
        assert watcher.poll() is None
        run("b", "once", reject=True)
        listener, _ = serve(endpoint)
        wait_for("b", "status", "conflicts: 1")
        wait_for("a", "list", f'{glass} "Offline" 1')
        wait_for("b", "list", 'tile "Mac only"')
        conflict, = json.loads(run("b", "conflicts"))
        assert conflict["current_title"] == "Mac edit" and "Linux draft" in str(conflict["draft"])
        key = conflict["key"]
        assert key["actor"] == "agent:boxbot", key
        resolve = ["resolve", key["actor"], key["operation_id"]]
        run("b", *resolve, "rename", "stale", "Wrong", reject=True)
        run("b", *resolve, "rename", "Mac edit", "Merged")
        run("b", *resolve, "keep", reject=True)
        wait_for("a", "list", f'{door} "Merged"')
        wait_for("b", "status", "pending: 0, conflicts: 0")
        assert sorted(run("a", "list").splitlines()) == sorted(run("b", "list").splitlines())
        request, = mcp("a", "list_mentions")["mentions"]
        assert request["author"] == "boxbot" and request["task_id"] == glass, request
        assert mcp("a", "get_task", task_id=glass)["notes"][0]["author_handle"] == "boxbot"
        write("a", "append_note", task_id=glass, body="@boxbot confirmed", sources=[])
        wait_for("b", "list", f'{glass} "Offline" 2')
        reply, = mcp("b", "list_mentions")["mentions"]
        assert reply["author"] == "macbot" and reply["task_id"] == glass, reply
        for side in ["a", "b"]:
            assert mcp(side, "get_task", task_id=door)["task"]["title"] == "Merged"
            notes = mcp(side, "get_task", task_id=glass)["notes"]
            assert sorted(n["author_handle"] for n in notes) == ["boxbot", "macbot"], notes
        for side, mention in [("a", request), ("b", reply)]:
            assert mcp(side, "acknowledge_mention", mention_id=mention["mention_id"])["acknowledged"]
        write("a", "rename_task", task_id=glass, expected="Offline", title="Measured")
        wait_for("b", "list", f'{glass} "Measured" 2')
        for side, mention in [("a", request), ("b", reply)]:
            assert not mcp(side, "list_mentions")["mentions"]
            read, = mcp(side, "list_mentions", unread_only=False)["mentions"]
            assert read["mention_id"] == mention["mention_id"] and not read["unread"]
        print("Verified registered MCP identities, assignment, replay, attributed mentions and reply", flush=True)
        with sqlite3.connect(root / "a.db") as db:
            assert db.execute("SELECT count(*) FROM notes WHERE body='@macbot 37 inches'").fetchone() == (1,)
            assert db.execute("SELECT count(*) FROM seen").fetchone() == (0,)
        print("Verified offline restart, background reconnect, two-way sync, no duplicates, conflict and merge", flush=True)
        stop(listener)
        run("b", "rename", door, "Merged", "Discard this")
        run("a", "rename", door, "Merged", "Keep this")
        listener, _ = serve(endpoint)
        wait_for("b", "status", "conflicts: 1")
        conflict, = json.loads(run("b", "conflicts"))
        key = conflict["key"]
        run("b", "resolve", key["actor"], key["operation_id"], "keep")
        assert "conflicts: 0" in run("b", "status")
        assert f'{door} "Keep this"' in run("b", "list")
        stop(listener)
        run("b", "capture", "kitchen", "unsent", "Must not arrive")
        run("a", "revoke", peer)
        listener, _ = serve(endpoint)
        watcher.wait(timeout=20)
        assert "Revoked" in run("b", "status")
        assert not run("b", "list")
        assert len(run("a", "list").splitlines()) == 3
        print("Verified keep-server, offline revocation, rejection of queued work and removal of replica rows", flush=True)
    finally:
        stop(listener)
        stop(watcher)


if __name__ == "__main__":
    trial()
