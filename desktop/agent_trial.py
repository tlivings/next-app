"""Exercise Rune onboarding against a freshly transferred, disposable Linux installation."""
import json
import os
from pathlib import Path
import secrets
import shlex
import subprocess as sp
import sys
import tempfile
import time
import uuid

repo = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(repo / "server/linux"))
from probe import Client

if not __debug__ or len(sys.argv) != 5:
    sys.exit("agent_trial.py USER@HOST REMOTE_BUNDLE REMOTE_BIN_DIR SYNC_IP")
host, bundle, binaries, ip = sys.argv[1:]
ssh = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", host]
name = "invite" + secrets.token_hex(4)
port, sync = 18796, 19149
root = Path(tempfile.mkdtemp(prefix="next-invitations-"))
deployment = "~/.local/share/next-" + name
os.umask(0o077)


def wait(stage):
    end = time.monotonic() + 35
    while not (root / stage).exists():
        if desktop.poll() is not None or time.monotonic() > end:
            raise RuntimeError("Desktop stopped at " + stage)
        time.sleep(.05)


def state():
    script = """
import sqlite3,hashlib
db=sqlite3.connect('file:current/data/main.db?mode=ro',uri=True)
for table in ('tasks','notes','changes','review_activity','seen','mentions','reminder_deliveries'):
    rows=db.execute('select * from '+table+' order by rowid').fetchall()
    if table=='review_activity': assert rows
    print(table,hashlib.sha256(repr(rows).encode()).hexdigest())
"""
    return sp.check_output(ssh + [f"cd {deployment} && python3 -"], input=script.encode())


def denied(api, method, **args):
    msg = dict(jsonrpc="2.0", id=72, method="tools/call", params=dict(name=method, arguments=args))
    api.post(msg, expected=401)


def refused(api, method, **args):
    try:
        api.call(method, **args)
    except RuntimeError as error:
        if str(error) == "MCP request rejected":
            return
        raise
    raise AssertionError("Expected refusal of " + method)


def exercise(agent):
    wait(agent + "-invited")
    ticket = (root / (agent + ".json")).read_bytes()
    key = root / (agent + ".key")
    accept = [sys.executable, "-B", repo / "server/accept.py"]
    code = sp.check_output(accept + [key], input=ticket, text=False).decode().split()[-1]
    assert key.stat().st_mode & 0o077 == 0
    replay = sp.run(accept + [root / "replay"], input=ticket, stderr=sp.PIPE)
    assert replay.returncode and b"Invitation unavailable" in replay.stderr
    api = Client(port, json.loads(key.read_text())["token"])
    api.path = "/agents/mcp"
    denied(api, "list_tasks")
    (root / "code").write_text(code)
    (root / (agent + "-claimed")).touch()
    wait(agent + "-approved")
    before = state()
    api.start()
    assert api.call("list_mentions")["handle"] == agent
    project = api.call("list_tasks")
    whole = agent.startswith("whole-")
    access = api.call("get_access")
    assert access["handle"] == agent
    assert access["scope"] == ("library" if whole else "project")
    assert access["project_id"] == project["project_id"]
    assert access["can_edit"] == agent.endswith("writer")
    if not access["can_edit"]:
        assert "Settings → Agents" in access["owner_step"]
    note = dict(operation_id=str(uuid.uuid4()), task_id="quote", body="Confirm the dimensions")
    capture = dict(operation_id=str(uuid.uuid4()), title="Unfiled follow-up", next=False)
    if whole:
        assert project["project_id"] is None
        assert {t["project_id"] for t in project["tasks"]} == {"kitchen", "other"}
        assert len(api.call("list_projects")["projects"]) == 2
        assert api.call("list_tasks", project_id="other")["tasks"][0]["task_id"] == "hidden"
        assert api.call("get_note", note_id="personal")["task_id"] is None
        assert "confidential" in api.call("get_note", note_id="hidden-promise")["body"]
        assert api.call("search", query="confidential")["hits"]
        assert api.call("task_activity", task_id="hidden")["events"]
        note["task_id"] = "hidden"
    else:
        assert project["project_id"] == "kitchen" and len(project["tasks"]) == 1
        refused(api, "list_tasks", project_id="other")
        refused(api, "get_task", task_id="hidden")
        refused(api, "get_note", note_id="personal")
        refused(api, "get_note", note_id="hidden-promise")
        assert not api.call("search", query="confidential")["hits"]
    if agent.endswith("reader"):
        task = api.call("get_task", task_id="quote")
        assert any(n["note_id"] == "quote-promise" for n in task["notes"])
        refused(api, "append_note", **note)
        refused(api, "capture_task", **capture)
        assert before == state()
    else:
        if whole:
            for dest in [None, "other"]:
                args = dict(capture, operation_id=str(uuid.uuid4()))
                if dest:
                    args["project_id"] = dest
                result = api.call("capture_task", **args)
                assert api.call("get_task", task_id=result["task_id"])["task"]["project_id"] == dest
        else:
            refused(api, "capture_task", project_id="other", **capture)
            refused(api, "append_note", **dict(note, task_id="hidden"))
        assert api.call("append_note", **note)["status"] == "accepted"
        assert api.call("get_task", task_id=note["task_id"])["notes"][0]["author_handle"] == agent
    (root / (agent + "-tested")).touch()
    wait(agent + "-revoked")
    denied(api, "get_access")
    denied(api, "list_tasks")
    print(agent, "verified", flush=True)


desktop = sp.Popen(["cargo", "test", "--locked", "--bin", "gtd", "desktop_live_onboarding",
                    "--", "--ignored", "--nocapture"], cwd=repo / "desktop", env=dict(os.environ, GTD_TRIAL_DIR=str(root)))
tunnel = None
try:
    wait("seeded")
    reserve = shlex.join(["python3", "-B", bundle + "/server/linux/manage.py", name, "reserve", binaries,
                          "v1", "--invitations", "--ip", ip, "--sync", str(sync), "--mcp", str(port)])
    sp.check_call(ssh + [reserve])
    tunnel = sp.Popen(ssh[:-1] + ["-oExitOnForwardFailure=yes", "-N", "-L",
                      f"127.0.0.1:{port}:127.0.0.1:{port}", host])
    sp.check_call([sys.executable, "-B", repo / "server/linux/handoff.py", host, name,
                   repo / "sync/target/debug/gtd-sync", root / "mac.db", root / "journal"])
    assert tunnel.poll() is None
    (root / "remote").touch()
    (root / "ready").touch()
    exercise("reader")
    exercise("writer")
    exercise("whole-reader")
    exercise("whole-writer")
    assert desktop.wait(timeout=30) == 0
finally:
    if tunnel:
        tunnel.terminate()
        tunnel.wait()
    if desktop.poll() is None:
        desktop.terminate()
        desktop.wait()
    sp.run(ssh + [f"systemctl --user disable --now next-{name}-sync next-{name}-mcp"])
