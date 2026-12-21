"""Restart and crash only the explicitly named synthetic Linux trial."""
import json
from pathlib import Path
import re
import subprocess as sp
import sys
import time
import uuid
from manage import check_data, client, ctl, healthy, run


def pids():
    return [int(sp.check_output(["systemctl", "--user", "show", "-p", "MainPID", "--value", unit])) for unit in names]


def verify():
    healthy(root, config)
    run(root / "current", "gtd-sync", "probe", f'{config["ip"]}:{config["sync"]}')
    api = client(root, config["mcp"])
    result = api.call("capture_task", **capture)
    assert result["task_id"] == task and result["status"] == "accepted"
    assert api.call("append_note", **note)["status"] == "accepted"
    notes = api.call("get_task", task_id=task)["notes"]
    assert len(notes) == 1 and notes[0]["body"] == note["body"]
    assert notes[0]["author_handle"] == api.call("get_access")["handle"]
    check_data(root / "current")


if not __debug__ or len(sys.argv) != 3 or sys.argv[1] != "--isolated" or not re.fullmatch("[A-Za-z0-9_-]+", sys.argv[2]):
    sys.exit("Use recovery.py --isolated NAME only on a disposable trial")
root = Path.home() / ".local/share" / ("next-" + sys.argv[2])
names = [root.name + "-" + role for role in ["sync", "mcp"]]
config = json.loads((root / "config.json").read_text())
capture = dict(operation_id=str(uuid.uuid4()), title="Restart and recovery check", next=False)
task = "agent-" + capture["operation_id"]
note = dict(operation_id=str(uuid.uuid4()), task_id=task, body="Committed before restart", sources=[])
verify()
before = pids()
ctl("restart", *names)
verify()
after = pids()
assert all(a and a != b for a, b in zip(after, before))
print("Restart passed, original operation and attributed note each replayed once", flush=True)
ctl("kill", "--signal=SIGKILL", "--kill-whom=main", *names)
print("Interrupted", flush=True)
for attempt in range(60):
    recovered = pids()
    if all(a and a != b for a, b in zip(recovered, after)):
        break
    time.sleep(0.2)
else:
    raise RuntimeError("No automatic recovery")
verify()
print("Automatic recovery, pinned listener, access denial, integrity and replay passed", recovered)
