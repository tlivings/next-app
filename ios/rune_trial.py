"""Build and exercise both native Rune hosts in an isolated iPhone simulator."""
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys

from check import ROOT, DEPLOYMENT, TARGET, simctl

SRC = ROOT / "ios/rune"
BUILD = ROOT / "ios/build/Rune"
BUNDLE = "org.next.runetrial"


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def install(device):
    run("xcrun", "simctl", "bootstatus", device, "-b")
    run("cargo", "build", "--locked", "--target", TARGET, "--features", "rune-lab", cwd=SRC,
        env=dict(os.environ, IPHONEOS_DEPLOYMENT_TARGET=DEPLOYMENT))
    binaries = SRC / "target" / TARGET / "debug"
    for host, delegate in [("standalone", "RuneIosSceneDelegate"), ("embedded", "RuneLab.RuneScene")]:
        app = BUILD / f"{host}.app"
        app.mkdir(parents=True, exist_ok=True)
        (app / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": f"{BUNDLE}.{host}",
            "CFBundleExecutable": "RuneLab",
            "CFBundleName": "RuneLab",
            "CFBundleDisplayName": f"Rune {host}",
            "CFBundlePackageType": "APPL",
            "CFBundleVersion": "1",
            "CFBundleShortVersionString": "1.0",
            "CFBundleSupportedPlatforms": ["iPhoneSimulator"],
            "MinimumOSVersion": DEPLOYMENT,
            "UIDeviceFamily": [1],
            "UILaunchScreen": {},
            "UIApplicationSceneManifest": {
                "UIApplicationSupportsMultipleScenes": False,
                "UISceneConfigurations": {"UIWindowSceneSessionRoleApplication": [
                    {"UISceneDelegateClassName": delegate, "UISceneConfigurationName": "Default Configuration"}
                ]},
            },
        }))
        if host == "standalone":
            shutil.copy(binaries / "rune-trial", app / "RuneLab")
        else:
            sdk = subprocess.check_output(["xcrun", "--sdk", "iphonesimulator", "--show-sdk-path"], text=True).strip()
            run("xcrun", "--sdk", "iphonesimulator", "swiftc", "-sdk", sdk, "-parse-as-library",
                "-target", f"arm64-apple-ios{DEPLOYMENT}-simulator",
                "-import-objc-header", SRC / "Host.h", SRC / "Host.swift",
                binaries / "librune_trial.a", "-framework", "AVFoundation", "-framework", "CoreMedia",
                "-framework", "Network", "-framework", "AudioToolbox", "-o", app / "RuneLab")
        run("codesign", "--force", "--sign", "-", app)
        simctl("install", device, app)


def verify(device):
    settings = {key: simctl("ui", device, key) for key in ("appearance", "content_size")}
    if any(value in ("unsupported", "unknown", "") for value in settings.values()):
        raise RuntimeError(f"Cannot restore simulator settings {settings}")
    try:
        for appearance, size, suite in [
            ("light", "large", "RuneTests"),
            ("dark", "accessibility-extra-extra-extra-large", "RuneScalingTests"),
        ]:
            simctl("ui", device, "appearance", appearance)
            simctl("ui", device, "content_size", size)
            run("xcodebuild", "test", "-project", ROOT / "ios/PlatformTests.xcodeproj",
                "-scheme", "PlatformTests", f"-only-testing:PlatformTests/{suite}",
                "-destination", f"platform=iOS Simulator,id={device}",
                "-derivedDataPath", ROOT / "ios/build/UITests", "-parallel-testing-enabled", "NO")
    finally:
        for key, value in settings.items():
            simctl("ui", device, key, value)


if __name__ == "__main__":
    install(sys.argv[1])
    verify(sys.argv[1])
