# Next for iPhone

[Installation and use](../ios/README.md) · [Runtime](IOS_ARCHITECTURE.md) · [Source inventory](IOS_INVENTORY.md) · [Verification log](IOS_VERIFICATION.md)

The signed NextPreview app targets iOS 17 or later. UIKit hosts Rune. The phone uses the shared Rust domain, a local SQLite store and an outbound sync client. It can run independently or join a library with owner approval.

## What has been demonstrated

| Path | Evidence | Limit |
| --- | --- | --- |
| Local work | [Signed phone](IOS_VERIFICATION.md#physical-results) captured a task and note offline, reopened and found them through Search. | One device and signing identity. |
| Installation and storage | [Device preview](IOS_VERIFICATION.md#stage-9-signed-preview) retained data through an in-place update and checked protection while locked. | Keep the same signing team and bundle ID. |
| Pairing and recovery | [Connected simulator](IOS_VERIFICATION.md#stage-7-simulator-result) exercised project and whole-library grants, reconnect and scope changes. | Physical camera, network permissions and suspension need their own evidence. |
| Interaction and performance | [Stage 8](IOS_VERIFICATION.md#stage-8-simulator-result) covers appearance, accessibility sizes and list performance. | Simulator timing cannot establish device responsiveness. |
| Reminders | The private library supports opted-in timed alerts. Day-only reminders remain silent. | Synced task alerts remain disabled. |

## Remaining verification

Check the [simulator regression results](IOS_VERIFICATION.md#sqlite-upgrade-check). Use the [desktop-to-phone audit](IOS_VERIFICATION.md#stage-7-desktop-to-phone-audit) and [shared client cases](CLIENT_PARITY.md) to check the same choices, results and recovery paths in an isolated library. Record device, OS, build and grant for each result.

1. Check VoiceOver, text sizes, keyboard dismissal, focus and returning to the original task or conversation.
2. Test camera pairing and private-network consent with disposable peers. Check offline edits across suspension and reconnect, then revoke access and check what remains visible.
3. Verify permission changes, scheduling, cancellation and cold-launch routing on a physical phone. Track [remote activity alerts](ARCHITECTURE.md#remote-activity-alerts-r32) separately.

Run the [simulator commands](IOS_VERIFICATION.md#stage-7-simulator-result) serially. For a device update, use the [signing procedure](IOS_VERIFICATION.md#build-sign-and-install). Record installation, launch, local behavior and sync separately.
