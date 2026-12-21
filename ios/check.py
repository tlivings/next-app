"""Run Next's standalone engine in a disposable iOS Simulator app container."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import plistlib
import sqlite3
import subprocess
import time
import uuid

ROOT = Path(__file__).resolve().parents[1]
BUNDLE = "org.next.enginecheck"
TARGET = "aarch64-apple-ios-sim"
DEPLOYMENT = "17.0"
APP = ROOT / "ios/build/EngineCheck.app"
SCHEMA = max(int(p.stem) for p in (ROOT / "core/src").glob("[0-9][0-9][0-9].sql"))


def run_suite(device):
    env = dict(os.environ, IPHONEOS_DEPLOYMENT_TARGET=DEPLOYMENT,
               CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUNNER=f"xcrun simctl spawn {device}")
    subprocess.run(["cargo", "test", "--locked", "--target", TARGET, "--tests",
                    "--no-fail-fast"], cwd=ROOT / "core", env=env, check=True)


def build(bundle=BUNDLE, app=APP):
    sync = ROOT / "sync"
    subprocess.run(["cargo", "build", "--locked", "--example", "ios_client",
                    "--target", TARGET], cwd=sync, check=True,
                   env=dict(os.environ, IPHONEOS_DEPLOYMENT_TARGET=DEPLOYMENT))
    library = sync / "target" / TARGET / "debug/examples/libios_client.a"
    app.mkdir(parents=True, exist_ok=True)
    (app / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": bundle,
        "CFBundleExecutable": "EngineCheck",
        "CFBundleName": "EngineCheck",
        "CFBundleDisplayName": "EngineCheck" if bundle == BUNDLE else "Trial " + bundle[-6:],
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
        "CFBundleShortVersionString": "1.0",
        "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
        "MinimumOSVersion": DEPLOYMENT,
        "UIDeviceFamily": [1],
        "UILaunchScreen": {},
        "NSCameraUsageDescription": "Scan a one-time Next pairing code.",
        "NSLocalNetworkUsageDescription": "Connect to your library’s main device for pairing and sync.",
        "UIApplicationSceneManifest": {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {
                "UIWindowSceneSessionRoleApplication": [
                    {"UISceneDelegateClassName": "EngineCheck.EngineScene"}
                ],
            },
        },
    }))
    entitlements = app.parent / "Simulator.entitlements"
    identifier = "NEXTSIM001." + bundle
    entitlements.write_bytes(plistlib.dumps({
        "application-identifier": identifier,
        "keychain-access-groups": [identifier],
        "com.apple.developer.default-data-protection": "NSFileProtectionComplete",
    }))
    sdk = subprocess.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
    subprocess.run(["xcrun", "--sdk", "iphonesimulator", "swiftc", "-sdk", sdk, "-parse-as-library",
                    "-target", f"arm64-apple-ios{DEPLOYMENT}-simulator",
                    "-Xlinker", "-sectcreate", "-Xlinker", "__TEXT",
                    "-Xlinker", "__entitlements", "-Xlinker", entitlements,
                    "-import-objc-header", ROOT / "ios/Engine.h",
                    *sorted((ROOT / "ios").glob("*.swift")), library,
                    "-o", app / "EngineCheck"], check=True)
    subprocess.run(["codesign", "--force", "--sign", "-", app], check=True)


def simctl(command, device, *args, **kwargs):
    return subprocess.check_output(["xcrun", "simctl", command, device, *args],
                                   text=True, **kwargs).strip()


def launch(device, root, phase):
    env = dict(os.environ, SIMCTL_CHILD_NEXT_RUN=root.name, SIMCTL_CHILD_NEXT_PHASE=phase)
    return simctl("launch", device, BUNDLE, env=env)


def wait_for(root, phase, launched):
    deadline = time.monotonic() + 45
    marker = root / f"{phase}.ok"
    while not marker.exists():
        failure = root / "failure.txt"
        if failure.exists():
            raise AssertionError(failure.read_text())
        if time.monotonic() > deadline:
            raise TimeoutError(f"{phase} timed out in {launched}")
        time.sleep(0.1)
    assert launched.endswith(": " + marker.read_text())
    print(f"PASS {phase} ({launched})", flush=True)


def run_phase(device, root, phase):
    launched = launch(device, root, phase)
    try:
        wait_for(root, phase, launched)
        if phase == "platform":
            simctl("launch", device, "com.apple.Preferences")
            wait_for(root, "background", launched)
            due = float((root / "background-due").read_text())
            assert (root / "background.ok").stat().st_mtime < int(due), "missed background transition"
            time.sleep(max(0, due + 3 - time.time()))
            assert simctl("launch", device, BUNDLE) == launched
            wait_for(root, "resume", launched)
    except BaseException:
        subprocess.run(["xcrun", "simctl", "terminate", device, BUNDLE], check=False)
        raise
    simctl("terminate", device, BUNDLE)
    drafts = list((root / "library").glob("*.capture"))
    expect_draft = phase in ("capture", "locked", "retry", "stale")
    assert len(drafts) == int(expect_draft), drafts


def inspect_platform(root, acknowledged=False):
    directory = root / "platform"
    assert directory.stat().st_mode & 0o777 == 0o700
    for file in directory.iterdir():
        assert file.stat().st_mode & 0o777 == 0o600, file.name
    checkpoint, = directory.glob("*.capture")
    assert json.loads(checkpoint.read_text())["fields"]["title"] == "Keep through suspension"
    with closing(sqlite3.connect((directory / "activity.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
        events = db.execute("SELECT sequence FROM review_activity ORDER BY sequence").fetchall()
        assert events == [(2,), (3,)], events
        seen = db.execute("SELECT kind, intent FROM changes WHERE kind LIKE 'Acknowledge%'").fetchall()
        assert seen == ([("AcknowledgeEvent", "3")] if acknowledged else []), seen
    return (directory / "identity.pub").read_bytes()


def platform(device, root):
    run_phase(device, root, "platform")
    identity = inspect_platform(root)
    assert len(identity) == 32
    time.sleep(9)
    run_phase(device, root, "cold")
    assert inspect_platform(root) == identity
    run_phase(device, root, "acknowledge")
    assert inspect_platform(root, acknowledged=True) == identity
    run_phase(device, root, "missing")
    assert inspect_platform(root, acknowledged=True) == identity
    if (root / "protection-unavailable.ok").exists():
        print("Simulator did not expose data protection class. Verify on physical device.")
    print("PASS identity continuity, file modes, draft and individual event review")


def read(root, name):
    path = root / "library" / name
    return closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True))


def inspect(root):
    with read(root, "tasks.db") as db:
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
        assert not db.execute("PRAGMA foreign_key_check").fetchall()
        assert db.execute("PRAGMA user_version").fetchone() == (SCHEMA,)
        assert db.execute("SELECT id,title,is_next FROM tasks ORDER BY id").fetchall() == [
            ("commit", "Committed before cleanup", 0),
            ("proposal", "Review proposal", 1),
            ("resume", "Resume me", 0),
            ("sam", "Call Sam", 0),
        ]
        changes = db.execute("SELECT operation_id,kind FROM changes ORDER BY sequence").fetchall()
        assert changes == [
            ("area", "CreateArea"),
            ("save-sam", "CaptureTask"),
            ("save-proposal", "CaptureTask"),
            ("rename", "RenameTask"),
            ("save-resume", "CaptureTask"),
            ("save-commit", "CaptureTask"),
            ("create", "CreateProject"),
            ("close", "CloseProject"),
        ], changes
    with read(root, "legacy.db") as db:
        assert db.execute("PRAGMA user_version").fetchone() == (35,)
        assert db.execute("SELECT title FROM tasks").fetchall() == [("Legacy",)]
    with read(root, "future.db") as db:
        assert db.execute("PRAGMA user_version").fetchone() == (999,)
    assert not list((root / "library").glob("*.capture*"))
    print("PASS independent SQLite and draft inspection")


def inspect_mechanics(root, queued):
    with read(root, "review.db") as db:
        assert db.execute("SELECT count(*) FROM tasks WHERE is_next").fetchone() == (int(queued),)
        assert db.execute("SELECT reversed FROM review_receipts WHERE operation_id='pick'").fetchone() == (int(not queued),)
    for name in ("batch", "project-main", "owner-main", "project-phone", "owner-phone"):
        phone = name.endswith("-phone")
        edited = phone or not queued
        with read(root, name + ".db") as db:
            assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)], name
            assert not db.execute("PRAGMA foreign_key_check").fetchall(), name
            task = db.execute("SELECT title,reminder_day FROM tasks WHERE id='plan'").fetchone()
            assert task == (("Garden", "2028-02-29") if edited else ("plan", None)), (name, task)
            note = db.execute("SELECT task_id,body,revision FROM note_history WHERE id='progress'").fetchone()
            assert note == (("plan", "Measured patio", 2) if edited else None), (name, note)
            private = db.execute("SELECT id FROM notes WHERE id='private'").fetchone()
            assert bool(private) == (name != "project-phone"), name
            idle = db.execute("SELECT maybe_later FROM tasks WHERE id='idle'").fetchone()
            assert idle == (int(not queued and name != "batch"),), name
            if phone:
                entries = db.execute("SELECT key,body FROM sync_queue ORDER BY ordinal")
                statuses = {json.loads(k)["operation_id"]: json.loads(v)["status"] for k, v in entries}
                assert list(statuses) == ["rename", "schedule", "append-progress", "correct"], statuses
                for status in statuses.values():
                    if queued:
                        assert status == "Queued", status
                    else:
                        assert "Accepted" in status["Settled"], status
    print("PASS independent SQLite inspection", "before delivery" if queued else "after restart")


def main(device, suite, platform_only):
    subprocess.run(["xcrun", "simctl", "bootstatus", device, "-b"], check=True, timeout=180)
    if suite:
        run_suite(device)
    build()
    simctl("install", device, APP)
    container = Path(simctl("get_app_container", device, BUNDLE, "data"))
    root = container / "Library/Application Support" / str(uuid.uuid4())
    print(root, flush=True)
    if platform_only:
        return platform(device, root)
    for phase in ("capture", "locked", "retry", "stale", "cancel", "verify"):
        run_phase(device, root, phase)
    inspect(root)
    run_phase(device, root, "queue")
    inspect_mechanics(root, queued=True)
    run_phase(device, root, "reconcile")
    run_phase(device, root, "reopen")
    inspect_mechanics(root, queued=False)
    platform(device, root)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device", nargs="?", default="booted")
    parser.add_argument("--suite", action="store_true", help="also run core tests in Simulator")
    parser.add_argument("--platform-only", action="store_true")
    args = parser.parse_args()
    main(args.device, args.suite, args.platform_only)
