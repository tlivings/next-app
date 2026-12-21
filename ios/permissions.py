"""Exercise system prompts and a cold notification tap using throwaway app identifiers."""

from check import BUNDLE, ROOT, APP, build, inspect_platform, simctl
import os
from pathlib import Path
import subprocess
import sys
import time
import uuid


def prompts(device):
    subprocess.run(["xcrun", "simctl", "bootstatus", device, "-b"], check=True, timeout=180)
    run = str(uuid.uuid4())
    roots = {}
    try:
        for choice in ("deny", "allow"):
            bundle = f"{BUNDLE}.{choice}.r{run}"
            app = APP.with_name("PromptCheck.app")
            build(bundle, app)
            simctl("install", device, app)
            container = Path(simctl("get_app_container", device, bundle, "data"))
            roots[choice] = container / "Library/Application Support" / run
        subprocess.run(["xcodebuild", "test", "-project", ROOT / "ios/PlatformTests.xcodeproj",
                        "-scheme", "PlatformTests", "-only-testing:PlatformTests/PlatformTests",
                        "-destination", f"platform=iOS Simulator,id={device}",
                        "-derivedDataPath", ROOT / "ios/build/UITests", "-parallel-testing-enabled", "NO"],
                       env=dict(os.environ, TEST_RUNNER_NEXT_TEST_RUN=run), check=True)
        for phase in ("deny", "enabled", "disabled", "allow", "tap"):
            root = roots["allow" if phase in ("tap", "allow") else "deny"]
            deadline = time.monotonic() + 5
            while not (root / f"{phase}.ok").exists():
                if time.monotonic() > deadline:
                    raise TimeoutError(phase)
                time.sleep(0.1)
            print("PASS", phase)
        for root in roots.values():
            inspect_platform(root)
        allowed = roots["allow"]
        if (allowed / "allow.ok").read_bytes() == (allowed / "tap.ok").read_bytes():
            raise AssertionError("notification did not launch a fresh process")
    finally:
        for choice, root in roots.items():
            if (root / "failure.txt").exists():
                print((root / "failure.txt").read_text())
            simctl("uninstall", device, f"{BUNDLE}.{choice}.r{run}")


if __name__ == "__main__":
    if not __debug__:
        sys.exit("Run without -O so verification assertions are enabled")
    prompts(sys.argv[1])
