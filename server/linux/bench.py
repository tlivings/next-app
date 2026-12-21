"""Time visibility between a dedicated Mac replica and an isolated Linux deployment."""
from pathlib import Path
import json
import os
import re
import shlex
import socket
import statistics
import subprocess as sp
import sys
import time
import uuid
from probe import Client

host, name, binary, directory, *options = sys.argv[1:]
if not re.fullmatch("[a-zA-Z0-9_-]+", name) or options not in ([], ["--recover-isolated"], ["--events"]):
    sys.exit("Use bench.py HOST NAME BINARY DIRECTORY [--recover-isolated | --events]")
if not __debug__:
    sys.exit("Assertions must be enabled")
root = Path(directory)
root.mkdir(mode=0o700, exist_ok=True)
ssh = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes"]


def remote(cmd):
    return sp.check_output(ssh + [host, f'cd "$HOME/.local/share/next-{name}" && ' + cmd], timeout=15).strip()


def local(*args, data=None):
    return sp.check_output([binary, *args], env=env, input=data, timeout=20).decode().strip()


def until(predicate):
    start = time.monotonic()
    while not predicate():
        if time.monotonic() - start > 30:
            raise TimeoutError("Change did not arrive")
        time.sleep(0.015)


def visible(task):
    offset = 0
    while True:
        page = api.call("list_tasks", offset=offset)
        if any(t["task_id"] == task for t in page["tasks"]):
            return True
        offset = page["next_offset"]
        if offset is None:
            return False


def recover():
    command = f'python3 "$HOME/.local/share/next-{name}/tools/recovery.py" --isolated {name}'
    queued = str(uuid.uuid4())
    with sp.Popen(ssh + [host, command], stdout=sp.PIPE, text=True) as proc:
        for line in proc.stdout:
            print(line.strip(), flush=True)
            if line.strip() == "Interrupted":
                assert local("capture", project, queued, "Queued during outage") == "Pending"
                assert "pending: 1" in local("status")
        assert proc.wait() == 0
    until(lambda: "pending: 0, conflicts: 0" in local("status"))
    assert remote(sync + "list").decode().count(queued) == 1
    print("Queued edit arrived once without restarting the watcher")


db = root / "mac.db"
env = dict(os.environ, GTD_DB=str(db))
config = json.loads(remote("cat config.json"))
project = config["project"]
endpoint = f'{config["ip"]}:{config["sync"]}'
sync = "GTD_DB=current/data/main.db current/gtd-sync "
if not db.exists():
    data = remote(sync + shlex.join(["invite", project, endpoint]) + " >/dev/null && cat current/data/main.db.sync/invite.json")
    peer = local("join", project, data=data)
    if not re.fullmatch("[a-f0-9]{64}", peer) or remote(sync + "pending").decode() != f"{peer} {project}":
        raise RuntimeError("Unexpected pending device")
    remote(sync + shlex.join(["approve", peer]))
    local("once")

with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
token = remote("cat token.env").decode().splitlines()[0].split("=", 1)[1]
tunnel = sp.Popen(ssh + ["-N", "-oExitOnForwardFailure=yes", "-L", f'127.0.0.1:{port}:127.0.0.1:{config["mcp"]}', host])
worker = sp.Popen([binary, "watch"], env=env, stdout=sp.DEVNULL)
try:
    for _ in range(100):
        try:
            api = Client(port, token).start()
            break
        except OSError:
            time.sleep(0.05)
    else:
        raise RuntimeError("MCP forwarding failed")
    record = root / "operation.json"
    if not record.exists():
        record.write_text(json.dumps(dict(operation_id=str(uuid.uuid4()), title="Preserve through upgrade", next=False)))
    operation = json.loads(record.read_text())
    task = api.call("capture_task", **operation)["task_id"]
    assert task == "agent-" + operation["operation_id"]
    until(lambda: task in local("list"))
    assert local("list").count(task) == 1
    print("Authorized MCP, denial, replay and paired read passed", flush=True)
    if options == ["--events"]:
        from events_test import post, frame, EXT
        info = json.load(post(port, token, "server/discover", 1))
        assert EXT in info["result"]["capabilities"]["extensions"]
        result = json.load(post(port, token, "events/list", 2))
        assert "mention.received" in [item["name"] for item in result["result"]["events"]]
        stream = post(port, token, "events/stream", 3, name="mention.received", arguments={})
        frame(stream, "active", 3)
        body = f"From Mac @{api.call('get_access')['handle']} " + str(uuid.uuid4())
        local("note", task, body)
        event = frame(stream, "event", 3)
        stream.close()
        assert event["data"]["taskId"] == task and body not in str(event)
        mention = next(m for m in api.call("list_mentions")["mentions"] if m["mention_id"] == event["data"]["sourceId"])
        assert mention["text"] == body and mention["unread"]
        assert api.call("get_task", task_id=task)["notes"]
        print("Mac edit → Linux commit → MCP mention push → authorized read passed")
        sys.exit(0)
    if options:
        recover()
        sys.exit(0)
    for direction in ["Linux → Mac", "Mac → Linux"]:
        samples = []
        for pause in [0.07, 0.41, 0.95, 1.62, 0.24, 1.18]:
            time.sleep(pause)
            op = str(uuid.uuid4())
            start = time.monotonic()
            if direction.startswith("Linux"):
                task = api.call("capture_task", operation_id=op, title="From Linux", next=False)["task_id"]
                until(lambda: task in local("list"))
            else:
                local("capture", project, op, "From Mac")
                until(lambda: visible(op))
            samples.append(round((time.monotonic() - start) * 1000))
        print(direction, "ms", samples, "median", statistics.median(samples), flush=True)
    until(lambda: "pending: 0, conflicts: 0" in local("status"))
finally:
    for process in (worker, tunnel):
        process.terminate()
        process.wait(timeout=10)
