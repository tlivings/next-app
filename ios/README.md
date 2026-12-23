# Next on iPhone

The [Next iOS Personal Use License](LICENSE) allows personal builds and source forks. You need Trevor Livingston’s written permission to submit the app to a store or distribute builds to others, including through TestFlight.

Use a Mac with full Xcode, rustup and the [source checkout](../README.md#run-on-macos). Choose a development build below. You can start with an empty local library and pair later.

## Install on your iPhone

The preview targets iOS 17 or later. Use Xcode with support for your device, sign in to your development account, connect and trust your iPhone and enable Developer Mode. Install the Rust device target from the checkout root.

```sh
rustup toolchain install 1.99.1 --profile minimal
rustup target add --toolchain 1.99.1 aarch64-apple-ios
open ios/NextPreview.xcodeproj
```

Create `ios/Preview.local.xcconfig` in each checkout you use for device builds. Replace both examples with your unique bundle identifier and Apple development team ID. [Preview.xcconfig](Preview.xcconfig) loads this Git-ignored file for builds and archives. Without it the project uses a placeholder identifier and has no team.

```xcconfig
PRODUCT_BUNDLE_IDENTIFIER = com.example.my-next
DEVELOPMENT_TEAM = ABCDE12345
```

Select **NextPreview**, choose your phone and run from Xcode or use the [command-line procedure](../planning/IOS_VERIFICATION.md#build-sign-and-install). Keep signing settings in the local file so Xcode project edits don't override them. For updates, reuse the exact team and identifier from your previous signed build. Renew the development signature before it expires. Deleting the app risks losing local work.

## Automatic notifications

With a whole-library pairing, use **Settings → Identity** to set the handle agents mention. Choose **Agent completions**, **Mentions** and **Timed reminders** independently under **This iPhone**. Allow alerts in iOS Settings. Keep the phone connected to the main device until you see **Saved on main device**. If a change is pending, reconnect and sync or reopen Next. The last confirmed choices apply until the main device receives the update.

APNs can deliver alerts while Next is closed. The notification text omits task and note contents. Opening a push opens Next without acknowledging the event. Private libraries schedule timed reminders locally. Project-only pairing cannot register for library alerts.

For your own development build, enable Push Notifications on your explicit Apple App ID and configure the [Linux sender](../server/linux/README.md#automatic-iphone-notifications). Add these settings to the ignored `ios/Preview.local.xcconfig` alongside your team and bundle identifier.

```xcconfig
NEXT_ENTITLEMENTS = PushProbe.entitlements
SWIFT_ACTIVE_COMPILATION_CONDITIONS = $(inherited) NEXT_APNS
```

Build with automatic signing and verify `aps-environment` is `development` in the exported app. Install over the existing app and open it once to register. The normal defaults keep shared alerts off. For an explicitly opted-in personal deployment only, the build setting `NEXT_INITIAL_ALERT_HANDLE` supplies the handle without @ and enables all three on first configuration. It is visible in the built app. Never put a device token or signing key in build settings.

## Test a push on your own iPhone

The optional [APNs sandbox probe](../planning/IOS_VERIFICATION.md#apns-sandbox-probe) tests one alert on a development-signed phone. Start with Apple’s console. To send from your own Linux host, follow the [private sender setup](../server/linux/README.md#send-a-sandbox-push). After testing, reinstall the automatic build without the probe flag.

## Try Simulator

With full Xcode and rustup on Apple silicon, use an installed iPhone simulator ID. The [build script](phone.py) installs and launches Next. Reinstalling the same bundle retains the simulator library.

```sh
(cd ios/rune && rustup show active-toolchain)
xcrun simctl list devices available
python3 -B ios/phone.py SIMULATOR_UDID
```

Replace `SIMULATOR_UDID` with the identifier beside an available iPhone. Run from the checkout root.

Add `--projects` to exercise the project inspector, note filing, settings and task selection in a disposable simulator library.

Use `--ordering` to test sorting, task and project drags, and saved order in a disposable library.

## Your first task

Tap **+** to create a task in the current list or project, or a new conversation in Notes. Library and Search ask where to file a new task. For unfiled **Quick Entry**, touch and hold the Next icon on the iPhone Home Screen and choose **Quick Entry**. Use the circle on a task row to complete it, or open the task to edit its title, filing and reminder. Send notes with Return. Notes in Library groups messages by conversation. Search finds tasks, projects and note text offline.

## Find your way around

Tap the project title to read and write project notes with **Details** collapsed. The project gear or **View settings → Project settings** opens the same screen with **Details** expanded. Tap the name to rename the project. Change the area or default assignee under **Details**. **Back** returns to the project task list. Each task has its own conversation and draft.

Review keeps the tabs in place and disables **+**. In Activity, switch between **Unseen** and **All activity** to resize the panel to the feed. Pull down at the top of a list or Activity and release after the haptic to refresh. The status appears above the content and closes automatically.

The tab bar opens **Next**, **Review**, **Library** and **Search**, in that order. **Library** includes Next, All tasks, Reminders, Notes and Review. Expand **More** for Maybe later, Completed and Dropped. Use the folder-plus in the Library toolbar to create a project. The reorder icon appears when multiple projects can be arranged. Upcoming reminders expand inline on Next. The dedicated Reminders view pins Today above a dated timeline and lets you expand gaps between reminders.

In Next, All tasks, Maybe later or a project, open **View settings → Filter and sort** to choose Created, Updated or Custom. Touch and hold a task title to lift the row. Drag within its section and the other rows slide aside. Release at the blue marker to save the new Custom order. To move several tasks together, use **Select** and drag a selected title. A badge shows how many tasks will move. You can also drag project names in Library. Dated reminders keep their time order.

Next shows the task title, with filing or reminder context when available. From an empty Next, tap **Start review** or the **Review** tab to open the first candidate. Both resume the current card if a review is underway. **Browse Library** becomes the primary action when the current focus has nothing to review. Open a task to see its notes and composer. Expand **Details** to change filing, assignment, Next status or reminder.

## Read and organize notes

Tap a task-note preview in **Notes** or **Search** to read that exact entry in its task. **Done** reveals the entry in the task history. **Back** returns to the filtered list or search. Independent and project notes retain **Open conversation** for history and replies. Filter Notes by kind, day, author, mention, project or linked task status. Sort by update, creation, title or project. The **Activity** button in list, task and conversation toolbars opens **Unseen**. **More** on a task or conversation offers copying and conversion. Converting a task removes its reminder.

<img src="../docs/iphone-next.png" width="220" alt="Upcoming reminders on Next"> <img src="../docs/iphone-library.png" width="220" alt="Library destinations"> <img src="../docs/iphone-reminders.png" width="220" alt="Reminders by day">

## Pair with a computer

On your Mac, open **Settings → Sync → Sync my whole library → Add device**. Whole-library access includes all projects and private notes. Scan within five minutes. Keep the invitation private and check that your phone can reach the main device over the [private network](../sync/README.md#private-network). On iPhone, open **View settings → Sync** for connection status and pairing. On an unpaired phone, **Scan pairing code** accepts a Next invitation. Compare the displayed code on the approving computer, approve there and tap **Sync now**. A Mac replica issues an invitation for its existing authority. Pull down at the top of any tab to sync the grant. **On this iPhone** returns to the separate local library. Project-only capture stays in the shared project.

Create a test task on the phone, add a note on the Mac and check that the note returns once. Before switching libraries, check for pending edits.

## Preferences and alerts

Open the top-right **View settings** control for area focus, filters and sorting, project settings where applicable, and **App settings**. **Appearance** follows the system by default and can be set to Light or Dark on this iPhone. Tap the selected tab again to return to its root.

Under **Task automation**, a whole-library owner can change when inactive tasks leave Next or move to Maybe later. Review the impact before enabling permanent deletion of completed or dropped tasks. Deletion also removes linked notes.

Use **Enable reminders** in the private library for timed alerts. Day-only reminders stay silent. Phone alerts for synced tasks are still pending.

[Mac guide](../desktop/README.md) · [Simulator tests and hardware results](../planning/IOS_VERIFICATION.md)
