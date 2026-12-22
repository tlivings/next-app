"""Verify the product app through XCTest, Mac Settings and a disposable Linux authority."""
import argparse
from contextlib import ExitStack, closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time
import uuid

from phone import ROOT, install, simctl
from replication import authority, desktop, mac, network, prepare_authority, query


def wait_for(path, process):
    deadline = time.monotonic() + 55
    while not path.exists():
        assert process.poll() is None and time.monotonic() < deadline, path.name
        time.sleep(0.1)


def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=20)


def wait_for_task(path, ui, title="Kitchen order"):
    deadline = time.monotonic() + 75
    while not (found := query(path, "SELECT id FROM tasks WHERE title=?", title)):
        assert ui.poll() is None and time.monotonic() < deadline, "Expected task not found"
        time.sleep(0.05)
    return found[0][0]


def project_trial(ui, main, link, data, root, state):
    phone = data / "Joined"
    peer = bytes(state["identity"]["public"]).hex()
    assert main("pending") == peer + " kitchen"
    assert (data / "code").read_text().strip() == peer[:12].upper()
    main("approve", peer)
    wait_for(phone / "selected", ui)
    db = phone / "replica.db"
    original = root / "linux/main.db"
    wait_for_task(db, ui)
    assert query(db, "SELECT id FROM projects") == [("kitchen",)]
    assert not query(db, "SELECT id FROM notes WHERE body='Personal'")
    assert not query(original, "SELECT id FROM tasks")
    before = link.connections
    link.reject_next = True
    # Poll the phone's own queue until acceptance. The Linux authority can be
    # committing its rollback journal on a separate kernel during the exchange.
    deadline = time.monotonic() + 30
    while True:
        rows = query(db, "SELECT body FROM sync_queue")
        if rows and all("Settled" in json.loads(body)["status"] for body, in rows):
            break
        assert ui.poll() is None and time.monotonic() < deadline
        time.sleep(0.05)
    assert not link.reject_next and link.connections - before >= 2
    assert query(original, "SELECT title,project_id FROM tasks") == [("Kitchen order","kitchen")]
    main("revoke",peer)
    assert ui.wait(timeout=60) == 0
    assert not (phone / "selected").exists()
    assert not query(data / "Next/tasks.db", "SELECT id FROM tasks")
    print("PASS project restriction, network failure, retry and revoked access")


def outcome_trial(ui, link, data, root, peer, outcome):
    authority_db = root / "linux/main.db"
    replica_db = data / "Joined/replica.db"
    title = f"Outcome {outcome}"
    if outcome == "denied":
        # Remove the write actor only for the fixture phone. Its owner read route stays valid.
        with closing(sqlite3.connect(authority_db)) as db, db:
            count = db.execute(
                "DELETE FROM actor_grants WHERE device=? AND actor='local-owner'", (peer,)
            ).rowcount
            assert count == 1
    else:
        def withhold_receipt():
            # Wait for the ordinary authority to commit, then simulate unavailable
            # receipt evidence before the proxy lets the response reach the client.
            if not query(authority_db, "SELECT 1 FROM tasks WHERE title=?", title):
                return False
            with closing(sqlite3.connect(authority_db)) as db, db:
                changed = db.execute("""
                    UPDATE receipts SET decision=NULL
                    WHERE decision IS NOT NULL AND json_extract(key,'$.actor')='local-owner'
                    AND json_extract(key,'$.operation_id') IN (
                        SELECT c.operation_id FROM changes c JOIN tasks t ON t.id=c.task_id
                        WHERE c.kind='CaptureTask' AND t.title=?
                    )
                """, (title,)).rowcount
                return changed == 1

        link.cut = withhold_receipt
        try:
            deadline = time.monotonic() + 60
            while not link.blocked.wait(0.1):
                assert ui.poll() is None and time.monotonic() < deadline, "The accepted reply was not intercepted"
        finally:
            link.cut = None
            link.release.set()

    assert ui.wait(timeout=100) == 0
    edits = [(json.loads(key), json.loads(body)) for key, body in query(replica_db, "SELECT key,body FROM sync_intents")]
    assert len(edits) == 1, edits
    key, edit = edits[0]
    assert edit["progress"] == {"Resolved": outcome.capitalize()}, edit
    assert title in json.dumps(edit["intent"]), edit
    change = query(authority_db, """
        SELECT t.title FROM changes c JOIN tasks t ON t.id=c.task_id
        WHERE c.kind='CaptureTask' AND c.operation_id=?
    """, key["operation_id"])
    expected = [(title,)] if outcome == "uncertain" else []
    assert change == expected, change
    assert query(authority_db, "SELECT title FROM tasks WHERE title=?", title) == expected
    if outcome == "uncertain":
        assert query(authority_db, "SELECT decision FROM receipts WHERE key=?", json.dumps(key, separators=(",", ":"))) == [(None,)]
    assert query(replica_db, "SELECT title FROM tasks WHERE title=?", title) == expected
    assert query(authority_db, "SELECT count(*) FROM owner_grants WHERE device=?", peer) == [(1,)]
    assert (data / "Joined/selected").exists()
    print(f"PASS {outcome} phone status, durable queue outcome and independent authority effects")


def test(device, project, outcome=None, automation=False):
    bundle = "org.next.iphone.r" + uuid.uuid4().hex
    prepare_authority()
    install(device, bundle)
    with ExitStack() as cleanup:
        cleanup.callback(simctl, "uninstall", device, bundle)
        data = Path(simctl("get_app_container", device, bundle, "data")) / "Library/Application Support"
        data.mkdir(parents=True, exist_ok=True)
        root = Path(cleanup.enter_context(tempfile.TemporaryDirectory(prefix="next-product-")))
        main, port = cleanup.enter_context(authority(root))
        link = cleanup.enter_context(network(port))
        initial = json.loads(main("inspect"))
        endpoint = f"127.0.0.1:{link.server_address[1]}"
        invite = next(line for line in main("owner", "invite", endpoint).splitlines() if line.startswith("{"))
        mac_peer = mac(root, "join", "", data=invite)
        main("owner", "approve", mac_peer[:12])
        mac(root, "once")
        if project:
            main("invite", "kitchen", endpoint)
            (root / "project-ticket").write_bytes((root / "linux/main.db.sync/invite.json").read_bytes())
        approval = desktop(root, "invitation")
        cleanup.callback(stop, approval)
        wait_for(root / "rendered", approval)
        (root / "qr.rgba").replace(data / "qr.rgba")
        method = "testPairedAutomationSettings" if automation else "testSyncOutcome" if outcome else ("testProject" if project else "testConnectedProduct")
        ui = subprocess.Popen(["xcodebuild", "test", "-project", ROOT / "ios/PlatformTests.xcodeproj",
            "-scheme", "PlatformTests", f"-only-testing:PlatformTests/ServicesTests/{method}",
            "-destination", f"platform=iOS Simulator,id={device}",
            "-derivedDataPath", ROOT / "ios/build/UITests", "-parallel-testing-enabled", "NO"],
            env=dict(os.environ, TEST_RUNNER_NEXT_PHONE=bundle, TEST_RUNNER_NEXT_OUTCOME=outcome or ("project" if project else "")))
        cleanup.callback(stop, ui)
        wait_for(data / "code", ui)
        state = json.loads((data / "Joined/replica.db.sync/state").read_bytes())
        mac_state = json.loads((root / "mac.db.sync/state").read_bytes())
        assert state["remote"] == dict(mac_state["remote"],project="kitchen" if project else "")
        assert state["identity"] != mac_state["identity"]
        if project:
            if automation:
                main("approve", bytes(state["identity"]["public"]).hex())
                assert ui.wait(timeout=100) == 0
                assert not query(root / "linux/main.db", "SELECT 1 FROM changes WHERE kind='SetInactivityPolicy'")
                return
            return project_trial(ui, main, link, data, root, state)
        (data / "code").replace(root / "phone-code")
        assert approval.wait(timeout=30) == 0
        if automation:
            assert ui.wait(timeout=100) == 0
            mac(root, "once")
            for path in [data / "Joined/replica.db", root / "linux/main.db", root / "mac.db"]:
                assert query(path, "SELECT next_days,later_days FROM inactivity_policy") == [(None, 14)]
            return
        if outcome:
            outcome_trial(ui, link, data, root, bytes(state["identity"]["public"]).hex(), outcome)
            final = json.loads(main("inspect"))
            assert all(initial[k] == final[k] for k in ("library", "role", "generation", "epoch"))
            return
        wait_for(data / "Joined/selected", ui)
        task = wait_for_task(data / "Joined/replica.db", ui, "Pull 0 local")
        main("rename",task,"Pull 0","Remote title")
        assert ui.wait(timeout=210) == 0
        mac(root, "once")
        for path in [data / "Joined/replica.db", root / "linux/main.db", root / "mac.db"]:
            tasks = query(path, "SELECT title FROM tasks ORDER BY title")
            assert tasks == [("Pull 1",), ("Pull 3",), ("Remote title",)], (path.name, tasks)
            # The Notes destination creates an independent note on the second pull.
            notes = query(path, "SELECT body FROM notes JOIN note_filing ON note_id=notes.id WHERE body='Pull 2' AND direct=0")
            assert notes == [("Pull 2",)], (path.name, notes)
            assert query(path, "PRAGMA integrity_check") == [("ok",)]
        assert query(data / "Next/tasks.db", "SELECT title FROM tasks") == [("Private",)]
        local = data / "Next/tasks.db"
        kinds = {k for k, in query(local, "SELECT kind FROM changes")}
        assert {"ConvertToNote", "UndoConversion", "CompleteTask", "ReopenTask",
                "DropTask", "RestoreTask", "SetAssignment"} <= kinds, kinds
        assert query(local, "SELECT body FROM notes") == [("Use blue ink",)]
        final = json.loads(main("inspect"))
        assert all(initial[k] == final[k] for k in ("library", "role", "generation", "epoch"))
        print("PASS Mac QR, Linux authority, all four pulls, separate local and paired storage")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device")
    suite = parser.add_mutually_exclusive_group()
    suite.add_argument("--project", action="store_true")
    suite.add_argument("--outcome", choices=("denied", "uncertain"))
    parser.add_argument("--automation", action="store_true", help="verify whole-library or project-scoped automation access")
    if not __debug__:
        parser.error("Run with assertions enabled")
    args = parser.parse_args()
    if args.automation and args.outcome:
        parser.error("--automation and --outcome select different tests")
    test(args.device, args.project, args.outcome, args.automation)
