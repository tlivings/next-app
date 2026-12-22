# Developing Next

Start with the [user guides](README.md#setup). Read [product intent](planning/PRD.md) for expected behavior and [architecture](planning/ARCHITECTURE.md) for ownership and invariants. The [planning index](planning/README.md) links the roadmap, verification logs and design records.

## Licensing contributions

For changes covered by the [Next iOS Personal Use License](ios/LICENSE), please include this permission in your pull request so Trevor can ship your changes with the app.

> I grant Trevor Livingston a worldwide, perpetual, nonexclusive, royalty-free license to use, modify, build, sign and distribute my contribution as part of Next, including through TestFlight and the App Store, for free or for a fee.

Other first-party contributions are licensed under the [MIT License](LICENSE).

## Where Python fits

The Mac and iPhone apps, sync service and MCP server run in Rust with native platform integration. The Python files support setup and verification. Use [accept.py](server/accept.py) to redeem an agent invitation. On Linux, [manage.py](server/linux/manage.py) installs and upgrades services and uses [probe.py](server/linux/probe.py) to check them. Run [handoff.py](server/linux/handoff.py) on the Mac only for an owner-approved library transfer. The remaining scripts build previews, run tests or measure behavior with disposable data.

## Find the right layer

| Change | Start here | Verify |
| --- | --- | --- |
| Commands, persistence and projections | [Rust core](core/src/lib.rs) and [interactive operations](core/src/interactive.rs) | [Client parity](planning/CLIENT_PARITY.md) including refusal and replay |
| Mac controls and packaging | [Desktop](desktop/) and [Mac guide](desktop/README.md) | [Smoke checks](planning/ROADMAP.md#desktop-evidence) and native interaction |
| iPhone screens or services | [Build](ios/README.md), [inventory](planning/IOS_INVENTORY.md) and [runtime](planning/IOS_ARCHITECTURE.md) | [iOS evidence](planning/IOS_VERIFICATION.md) and [remaining work](planning/IOS_PLAN.md) |
| Replication | [Sync](sync/README.md) | [Isolated trial](sync/README.md#reproduce-the-trial) |
| Agent tools or deployment | [MCP](server/README.md) and [Linux](server/linux/README.md) | [Server checks](server/README.md#verify) |

Install rustup and the macOS developer tools for the desktop. Each crate has its own lockfile. Run commands from the indicated directory so rustup can select the pinned toolchain. For manual checks use the [temporary Mac library](README.md#run-on-macos) and disposable peers. Never attach fixtures to your everyday library.

## Local checks

Run each suite from the repository root with an isolated library for manual checks.

```sh
(cd core && cargo test --locked)
(cd desktop && cargo test --locked)
```

To measure task snapshot reads, switching between All and Next, and Down Arrow navigation in isolated 50-task and 500-task libraries, run the following with other builds idle. The headless Rune test includes the frame after each keypress and excludes native display latency.

```sh
(cd desktop && cargo test --locked --release --bin gtd list_latency -- --ignored --nocapture)
```

The Notes check times the first switch from All to 112 long notes grouped under 14 tasks. It also opens an offscreen note and checks that Select All includes every note.

```sh
(cd desktop && cargo test --locked --release --bin gtd switching_to_notes -- --nocapture)
```


## Before submitting

Include steps to reproduce, expected behavior, checks run and remaining limitations. Use synthetic examples for screenshots and issue reports. Exclude credentials, invitation text, real task content, database files and signing profiles. Update the affected guide and include the matching parity case for shared behavior.

The [website](docs/index.html) is static. Open it locally in a browser. Keep images in `docs/` so a static host can serve that directory alone. Use [Rune capture](desktop/smoke.sh) with disposable data and the iPhone [visual tests](ios/phone.py) with `--visual`. Inspect exported XCTest attachments before publishing. Check narrow screens, keyboard navigation, image links and setup examples.

## Design and history

[Notes](planning/NOTES_PLAN.md) · [Performance](planning/PERFORMANCE_PLAN.md) · [Command contracts](planning/PROJECTION_PLAN.md)

## Visual references

[Project inspector on Mac and iPhone](planning/mockups/notes/inspector.html) shows project and task selection, settings and note drafts.

[Project notes on Mac and iPhone](planning/mockups/notes/project.html) compares three interactive design studies.

[Roomier iPhone task entry study](planning/mockups/iphone/roomier-task-entry.png) · [Task detail on iOS with zero and two notes](planning/mockups/iphone/task-note-count.png) · [Desktop workspace](docs/workspace.png) · [Desktop Review](planning/mockups/desktop/review.png) · [Review after a pick](planning/mockups/desktop/review-next.png)

Earlier color and layout studies are design references. They do not define release scope.

[Mac color study](planning/mockups/desktop/accent-options.png) · [iPhone color study](planning/mockups/iphone/accent-options.png)
