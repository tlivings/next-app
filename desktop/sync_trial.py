"""Run Rune against a disposable project authority or use --owner for Linux setup on loopback."""
import json
from pathlib import Path
import os
import shlex
import subprocess as sp
import sys
import tempfile
import time

repo = Path(__file__).resolve().parents[1]
root = Path(tempfile.mkdtemp(prefix="next-desktop-"))
owner = sys.argv[1:] == ["--owner"]
remote = len(sys.argv) > 1 and not owner
ssh = ["ssh", "-T", "-oBatchMode=yes", "-oStrictHostKeyChecking=yes", sys.argv[1]] if remote else []
other = sp.check_output(ssh + ['mktemp -d "$HOME/next-main.XXXXXXXX"'], text=True).strip() if remote else str(root)
binary = sys.argv[2] if remote else str(repo / "sync/target/debug/gtd-sync")
ip = sys.argv[3] if remote else "127.0.0.1"
db = other + "/main.db"
if owner:
    installation = root / ".local/share/next-main"
    release = installation / "current"
    (release / "data").mkdir(parents=True)
    (release / "gtd-sync").symlink_to(binary)
    db = str(release / "data/main.db")
print("Trial directories", root, other, flush=True)


def command(*args):
    cmd = ["env", "GTD_DB=" + db, binary, *args]
    return ssh + ["exec " + shlex.join(cmd)] if remote else cmd


def run(*args):
    return sp.check_output(command(*args), timeout=15, text=True).strip()


def manage(*args, denied=False):
    result = sp.run([sys.executable, "-B", repo / "server/linux/manage.py", "main", *args],
                    env=dict(os.environ, HOME=str(root)), capture_output=True, text=True, timeout=15)
    assert (result.returncode != 0) == denied, result.stderr
    return result.stdout.strip()


def owner_invitation(endpoint):
    host, port = endpoint.split(":")
    (installation / "config.json").write_text(json.dumps(dict(ip=host, sync=int(port))))
    manage("invite")
    manage("invite", denied=True)
    manage("cancel")
    return next(line.encode() for line in manage("invite").splitlines() if line.startswith("{"))


def approve_owner(peer):
    code = peer[:12].upper()
    manage("approve", code[:-1], denied=True)
    assert not manage("devices")
    assert sp.run(command("approve", peer), capture_output=True).returncode != 0
    manage("approve", code)
    manage("approve", code, denied=True)
    assert manage("devices") == peer


def start(address):
    cmd = command("serve", address)
    if remote:
        # End the remote listener when this test closes its stdin.
        cmd = ssh + [cmd[-1][5:] + ' & pid=$!; trap "kill $pid" EXIT; cat >/dev/null']
    proc = sp.Popen(cmd, stdin=sp.PIPE, stdout=sp.PIPE, text=True)
    line = proc.stdout.readline()
    assert line.startswith("Listening on "), line
    return proc, line.strip().split()[-1]


def stop(proc):
    if proc.poll() is None:
        if remote:
            proc.stdin.close()
        else:
            proc.terminate()
        proc.wait(timeout=10)


def wait(name):
    end = time.monotonic() + 60
    while not (root / name).exists():
        assert test.poll() is None and time.monotonic() < end, name
        time.sleep(0.1)


def signal(name):
    (root / name).touch()


run("init", "kitchen", "Kitchen")
run("capture", "kitchen", "door", "Measure")
listener, endpoint = start(ip + ":0")
test = None
try:
    if owner:
        data = owner_invitation(endpoint)
    else:
        run("invite", "kitchen", endpoint)
        invite = db + ".sync/invite.json"
        data = sp.check_output(ssh + ["cat " + shlex.quote(invite)]) if remote else Path(invite).read_bytes()
    (root / "invite").write_bytes(data)
    test = sp.Popen(["cargo", "test", "--locked", "--bin", "gtd", "desktop_live_replica", "--", "--ignored", "--nocapture"],
                    cwd=repo / "desktop", env=dict(os.environ, GTD_TRIAL_DIR=str(root)))
    wait("key")
    peer = (root / "key").read_text()
    if owner:
        approve_owner(peer)
    else:
        assert len(peer) == 64 and run("pending") == peer + " kitchen"
        run("approve", peer)
    signal("approved")
    wait("ready")
    for i, title in enumerate(["Measure", "Merged"]):
        stop(listener)
        signal("offline" if i == 0 else "offline2")
        wait(f"edited{i}")
        run("rename", "door", title, "Remote")
        listener, _ = start(endpoint)
        signal(f"online{i}")
        wait(f"resolved{i}")
        expected = "Merged" if i == 0 else "Remote"
        end = time.monotonic() + 20
        while run("list") != f'door "{expected}" 0':
            assert time.monotonic() < end
            time.sleep(0.3)
        print("Both libraries show", expected, flush=True)
    if owner:
        manage("revoke", peer)
        assert not manage("devices")
    else:
        run("revoke", peer)
    signal("revoked")
    assert test.wait(timeout=20) == 0
finally:
    stop(listener)
    if test is not None and test.poll() is None:
        test.terminate()
        test.wait()
