"""Install Next on a simulator. --test uses a unique, disposable container."""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import plistlib
import sqlite3
from statistics import median
import subprocess
import uuid
from check import ROOT, DEPLOYMENT, TARGET, simctl
from rune_trial import SRC, run

BUILD = ROOT / "ios/build/Phone"
APP = BUILD / "Next.app"


def install(device, bundle):
    run("xcrun", "simctl", "bootstatus", device, "-b")
    features = ["--features", "simulator-tests"] if bundle.startswith("org.next.iphone.r") else []
    run("cargo", "build", "--locked", "--lib", "--target", TARGET, *features, cwd=SRC,
        env=dict(os.environ, IPHONEOS_DEPLOYMENT_TARGET=DEPLOYMENT))
    APP.mkdir(parents=True, exist_ok=True)
    preview_info = plistlib.loads((ROOT / "ios/Preview-Info.plist").read_bytes())
    (APP / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleIdentifier": bundle, "CFBundleExecutable": "Next", "CFBundleName": "Next",
        "CFBundleDisplayName": f"Next {bundle[-6:]}" if features else "Next",
        "CFBundlePackageType": "APPL", "CFBundleVersion": "1", "CFBundleShortVersionString": "1.0",
        "CFBundleSupportedPlatforms": ["iPhoneSimulator"], "MinimumOSVersion": DEPLOYMENT,
        "UIDeviceFamily": [1], "UILaunchScreen": {},
        "NSCameraUsageDescription": "Scan a Next pairing code from your trusted computer.",
        "NSLocalNetworkUsageDescription": "Connect directly to your library authority.",
        "UIApplicationShortcutItems": preview_info["UIApplicationShortcutItems"],
        "UIApplicationSceneManifest": {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {"UIWindowSceneSessionRoleApplication": [
                {"UISceneDelegateClassName": "Next.NextScene"}
            ]},
        },
    }))
    entitlements = BUILD / "Next.entitlements"
    identifier = "NEXTSIM001." + bundle
    entitlements.write_bytes(plistlib.dumps({
        "application-identifier": identifier, "keychain-access-groups": [identifier],
        "com.apple.developer.default-data-protection": "NSFileProtectionComplete",
    }))
    sdk = subprocess.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
    flags = ["-D", "NEXT_TESTS"] if features else []
    run("xcrun", "--sdk", "iphonesimulator", "swiftc", "-sdk", sdk, "-parse-as-library", *flags,
        "-target", f"arm64-apple-ios{DEPLOYMENT}-simulator",
        "-Xlinker", "-sectcreate", "-Xlinker", "__TEXT", "-Xlinker", "__entitlements", "-Xlinker", entitlements,
        "-import-objc-header", SRC / "Next.h", SRC / "Next.swift", SRC / "Services.swift",
        SRC / "Performance.swift",
        ROOT / "ios/Storage.swift", ROOT / "ios/Notifications.swift", ROOT / "ios/Pairing.swift",
        SRC / "target" / TARGET / "debug/librune_trial.a", "-framework", "AVFoundation",
        "-framework", "CoreMedia", "-framework", "Network", "-framework", "AudioToolbox",
        "-o", APP / "Next")
    run("codesign", "--force", "--sign", "-", APP)
    simctl("install", device, APP)


def verify(device, bundle):
    data = Path(simctl("get_app_container", device, bundle, "data")) / "Library/Application Support"
    for folder, expected in {
        "Next": [
            ("Buy tea", 0, None, None), ("Call Sam today", 1, None, None),
            ("Resume this", 0, None, None),
        ],
        "Recovery": [("Refile me", 0, None, None), ("Retry once", 1, None, None)],
        "Work": [
            ("Cover art", 0, "Work", "Field Guide"), ("Design review", 1, "Work", None),
            ("Personal", 0, None, None),
        ],
    }.items():
        verify_library(data / folder, expected)
    with closing(sqlite3.connect((data / "Next/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        messages = db.execute("""
            SELECT n.body,t.title FROM notes n JOIN changes c USING(operation_id)
            JOIN tasks t ON t.id=c.task_id ORDER BY c.sequence
        """).fetchall()
        assert messages == [(body, "Call Sam today") for body in
                            ("First message revised", "Second message", "Unsent reply")], messages
    with closing(sqlite3.connect((data / "Recovery/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT completion_id IS NOT NULL FROM projects WHERE name='Archive'").fetchone() == (1,)
    with closing(sqlite3.connect((data / "Navigation/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT count(*) FROM tasks").fetchone() == (45,)
        assert db.execute("SELECT count(*) FROM changes").fetchone() == (45,)
    verify_projects(data)
    verify_attention(data)
    verify_stage7(data)
    print("PASS independent SQLite checks, membership, history, notes, checkpoints and passive navigation")


def verify_projects(data):
    with closing(sqlite3.connect((data / "Work/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        filed = db.execute("""
            SELECT n.body, f.direct, p.name, f.subject FROM notes n
            JOIN note_filing f ON n.id=f.note_id LEFT JOIN projects p ON p.id=f.project_id
            JOIN changes c ON c.operation_id=n.operation_id ORDER BY c.sequence
        """).fetchall()
        assert [r[:3] for r in filed] == [
            ("Printer confirmed", 1, "Field Guide"), ("Book ideas\nRead these next", 0, None),
            ("Start Friday", 0, None)], filed
        assert filed[1][3] == filed[2][3] != filed[0][3]
        assert db.execute("""
            SELECT p.name FROM sidebar_order s JOIN projects p ON s.id=p.id
            WHERE s.completion_id IS NULL ORDER BY s.position DESC
        """).fetchall() == [("Studio",), ("Field Guide",)]
    with closing(sqlite3.connect((data / "Parity/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT area_id, completion_id FROM projects").fetchall() == [("home", None)]
        assert db.execute("""
            SELECT title, project_id, area_id, completed_ms IS NOT NULL FROM tasks ORDER BY title
        """).fetchall() == [(title, "team", None, 1) for title in "ABCD"]
        for kind in ("SetProjectArea", "ReorderView", "CloseProject", "ReopenProject", "DeleteTask"):
            assert db.execute("SELECT count(*) FROM changes WHERE kind=?", (kind,)).fetchone() == (1,), kind
        assert db.execute("SELECT mode FROM sort_preferences WHERE view = ?", ('{"Project":"team"}',)).fetchone() == ('"Custom"',)
        assert not db.execute("SELECT 1 FROM notes WHERE id='during-preview'").fetchall()
    export = (data / "project-copy-check.txt").read_text()
    assert export.startswith("# Field Guide\n- [ ] Cover art\n\n## Project notes\n\n"), export
    assert export.endswith("\n\nPrinter confirmed"), export
    print("PASS project filing, organization, history and Markdown")


def verify_library(root, expected):
    assert not list(root.glob("*.capture")), "capture checkpoint survived save or cancel"
    assert not list(root.glob("*.editors")), "sent reply left a resumable editor"
    with closing(sqlite3.connect((root / "tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        rows = db.execute("""
            SELECT t.title,t.is_next,a.name,p.name FROM tasks t
            LEFT JOIN projects p ON p.id=t.project_id
            LEFT JOIN areas a ON a.id=coalesce(p.area_id,t.area_id)
            ORDER BY t.title
        """).fetchall()
        assert rows == expected, (root.name, rows)
        assert db.execute("SELECT count(*) FROM changes WHERE kind='CaptureTask'").fetchone() == (len(expected),)
        assert not db.execute("SELECT 1 FROM changes WHERE kind LIKE 'Acknowledge%'").fetchall()
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]


def verify_attention(data):
    with closing(sqlite3.connect((data / "ThreadSeen/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        seen = db.execute("""
            SELECT r.body FROM changes c JOIN review_activity r ON r.sequence=CAST(c.intent AS INTEGER)
            WHERE c.kind='AcknowledgeEvent' ORDER BY r.sequence
        """).fetchall()
        assert seen == [("First update",), ("Middle update",), ("Final update",)], seen
    with closing(sqlite3.connect((data / "Attention/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("""
            SELECT r.body FROM changes c JOIN review_activity r ON r.sequence=CAST(c.intent AS INTEGER)
            WHERE c.kind='AcknowledgeEvent'
        """).fetchall() == [("Middle update",)]
        note = db.execute("SELECT body, revision FROM notes WHERE id='older'").fetchone()
        assert note[0].endswith(" revised") and note[1] == 3, note
        assert db.execute("SELECT is_next FROM tasks WHERE id='wall'").fetchone() == (0,)
        assert db.execute("SELECT count(*) FROM review_receipts WHERE choice='prepare'").fetchone() == (1,)
        assert db.execute("""
            SELECT s.task_id, s.through = max(a.sequence)
            FROM seen s JOIN changes c ON c.task_id = s.task_id
            JOIN review_activity a ON a.sequence = c.sequence
            WHERE s.task_id IN ('desk', 'lamp', 'window')
            GROUP BY s.task_id ORDER BY s.task_id
        """).fetchall() == [("desk", 1), ("lamp", 1), ("window", 1)]
    assert (data / "copy-check.txt").read_text() == "Window\n\nMiddle update"
    print("PASS independent note revision, clipboard, event acknowledgement and review checks")


def verify_stage7(data):
    with closing(sqlite3.connect((data / "CaptureDestinations/tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("""
            SELECT title, project_id, area_id, is_next, reminder_day
            FROM tasks ORDER BY title
        """).fetchall() == [
            ("Area selected first", "atlas", "home", 0, None),
            ("From Reminders", "studio", None, 0, db.execute("SELECT date('now','localtime')").fetchone()[0]),
            ("Inherits Work", "studio", None, 0, None),
            ("Project selected first", "atlas", "home", 0, None),
        ]
        assert db.execute("SELECT count(*) FROM changes WHERE kind='CaptureTask'").fetchone() == (4,)
        assert db.execute("""
            SELECT kind FROM changes
            WHERE task_id=(SELECT id FROM tasks WHERE title='From Reminders')
              AND kind IN ('SetTaskArea','MoveTask')
            ORDER BY sequence
        """).fetchall() == [("SetTaskArea",), ("MoveTask",)]
    folder = data / "WriteRecovery"
    original_ops = json.loads((folder / "rolled-back-batch.json").read_text())
    with closing(sqlite3.connect((folder / "tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("""
            SELECT operation_id FROM changes WHERE kind='SetAssignment' ORDER BY sequence
        """).fetchall() == [(op,) for op in original_ops]
        assert db.execute("""
            SELECT id, assignment FROM tasks WHERE id LIKE 'batch-%' ORDER BY id
        """).fetchall() == [("batch-first", "Riley"), ("batch-last", "Riley")]
        reminders = db.execute("""
            SELECT id, reminder_day, reminder_version
            FROM tasks WHERE id LIKE '%-reminder' ORDER BY id
        """).fetchall()
        assert reminders[0][:2] == ("clear-reminder", "2035-06-11"), reminders
        assert reminders[1][:2] == ("replace-reminder", "2035-06-10"), reminders
        assert reminders[1][2] == reminders[0][2] + 1, reminders
        assert db.execute("SELECT count(*) FROM changes WHERE kind='SetReminder'").fetchone() == (5,)
    print("PASS independent project and area capture, day-only capture, atomic batch retry and reminder versions")


def verify_performance(data):
    root = data / "Next"
    with closing(sqlite3.connect((root / "tasks.db").as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT count(*) FROM tasks WHERE is_next = 1").fetchone() == (323,)
        assert db.execute("SELECT count(*) FROM notes").fetchone() == (96,)
        assert db.execute("SELECT title FROM tasks WHERE title LIKE 'Perf saved %' ORDER BY title").fetchall() == [
            (f"Perf saved {sample}",) for sample in range(1, 4)
        ]
        assert not list(root.glob("*.capture")), "a successful save left a capture checkpoint"
    measurements = {}
    for line in (root / "worker-performance.tsv").read_text().splitlines():
        label, milliseconds = line.split("\t")
        measurements.setdefault(label, []).append(float(milliseconds))
    for label, minimum in [("open", 3), ("initial-snapshot", 3), ("search", 3), ("draft", 3),
                           ("capture", 3), ("refresh-snapshot", 3)]:
        samples = measurements[label]
        assert len(samples) >= minimum, (label, samples)
        print(f"NEXT_PERF_WORKER {label} n={len(samples)} median={median(samples):.2f}ms max={max(samples):.2f}ms")
    for sample in range(1, 6):
        interval, late, longest, footprint = (data / f"scroll-performance-{sample}.tsv").read_text().split()
        assert int(interval) > 0 and int(footprint) > 0, (interval, footprint)
        print(f"NEXT_PERF_SCROLL {sample} intervals={interval} late={late} longest={float(longest):.2f}ms "
              f"footprint={int(footprint) / 1048576:.1f}MiB")
    print("PASS independent benchmark captures and note fixture")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("device")
    suite = parser.add_mutually_exclusive_group()
    suite.add_argument("--test", action="store_true")
    suite.add_argument("--detail", action="store_true", help="check long project names in task detail")
    suite.add_argument("--automation", action="store_true", help="check library policy editing and persistence")
    suite.add_argument("--feedback", action="store_true", help="check pull to refresh and task undo")
    suite.add_argument("--attention", action="store_true", help="test note conflicts, clipboard and event review")
    suite.add_argument("--stage7", action="store_true", help="test capture destinations, batch rollback and stale reminders")
    suite.add_argument("--reminder", action="store_true", help="test real simulator banner and cold routing")
    suite.add_argument("--performance", action="store_true", help="benchmark a disposable long-list fixture")
    suite.add_argument("--visual", action="store_true", help="check appearance and layout on a disposable library")
    suite.add_argument("--projects", action="store_true", help="check project inspectors, notes, filing and selection")
    suite.add_argument("--ordering", action="store_true", help="check sorting and drag ordering")
    args = parser.parse_args()
    testing = args.test or args.detail or args.feedback or args.reminder or args.attention or args.stage7 or args.performance or args.visual or args.automation or args.projects or args.ordering
    if testing and not __debug__:
        parser.error("Run without -O so verification assertions are enabled")
    bundle = "org.next.iphone"
    if testing:
        bundle += ".r" + uuid.uuid4().hex
    install(args.device, bundle)
    if testing:
        name = "ReminderTests" if args.reminder else "PhoneTests"
        if args.ordering:
            name += "/testDragOrder"
        if args.detail:
            name += "/testTaskDetailLayout"
        if args.automation:
            name += "/testTaskAutomationSettings"
        if args.feedback:
            name += "/testListFeedback"
        if args.performance:
            name = "PhonePerformanceTests"
        only = [f"-only-testing:PlatformTests/{name}"]
        if args.projects:
            only = [f"-only-testing:PlatformTests/PhoneTests/{method}" for method in
                    ("testSettingsAppearanceAndSyncNavigation", "testWork", "testOrganizationAndSelection")]
        if args.attention:
            only = [f"-only-testing:PlatformTests/PhoneTests/{method}" for method in
                    ("testThreadSeen", "testAttentionAndNoteConflict", "testEmptyNextWithoutCandidates", "testReviewStartPerformance")]
        if args.visual:
            only = [f"-only-testing:PlatformTests/PhoneTests/{method}" for method in
                    ("testSettingsAppearanceAndSyncNavigation", "testHomeScreenQuickEntry", "testTaskDetailLayout")]
        if args.stage7:
            only = [f"-only-testing:PlatformTests/PhoneTests/{method}" for method in
                    ("testCaptureDestinationsAndReminderPicker", "testBatchRollbackAndStaleReminders")]
        try:
            run("xcodebuild", "test", "-project", ROOT / "ios/PlatformTests.xcodeproj",
                "-scheme", "PlatformTests", *only,
                "-destination", f"platform=iOS Simulator,id={args.device}",
                "-derivedDataPath", ROOT / "ios/build/UITests", "-parallel-testing-enabled", "NO",
                env=dict(os.environ, TEST_RUNNER_NEXT_PHONE=bundle))
            if args.test:
                verify(args.device, bundle)
            elif args.ordering:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                path = data / "Library/Application Support/Ordering/tasks.db"
                with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
                    assert db.execute("SELECT mode FROM sort_preferences").fetchall() == [('"Custom"',)]
                    assert db.execute("SELECT title FROM task_slots JOIN tasks USING(id) ORDER BY project_rank DESC").fetchall() == [("B",), ("D",), ("A",), ("C",)]
                    assert db.execute("SELECT count(*) FROM changes WHERE kind='ReorderView'").fetchone() == (5,)
            elif args.projects:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                verify_projects(data / "Library/Application Support")
            elif args.automation:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                path = data / "Library/Application Support/PolicySettings/tasks.db"
                with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
                    assert db.execute("SELECT days, completed_days FROM retention_policy").fetchall() == [(47, None)]
            elif args.feedback:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                path = data / "Library/Application Support/Feedback/tasks.db"
                with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
                    rows = db.execute("SELECT title,maybe_later,is_next FROM tasks ORDER BY title").fetchall()
                    assert rows == [("Dismiss change", 1, 0), ("Expire change", 1, 0), ("Reverse change", 0, 1)], rows
            elif args.attention or args.stage7:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                check_fixture = verify_attention if args.attention else verify_stage7
                check_fixture(data / "Library/Application Support")
            elif args.performance:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                verify_performance(data / "Library/Application Support")
            elif args.reminder:
                data = Path(simctl("get_app_container", args.device, bundle, "data"))
                path = data / "Library/Application Support/Next/tasks.db"
                with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
                    assert db.execute("SELECT title,reminder_ms FROM tasks").fetchall() == [("Cold launch", None)]
                    assert db.execute("SELECT count(*) FROM changes WHERE kind='AcknowledgeReminder'").fetchone() == (1,)
        finally:
            simctl("uninstall", args.device, bundle)
    else:
        print(simctl("launch", args.device, bundle))
