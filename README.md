# Next

Next is a personal task manager for Mac and iPhone. Capture a thought, pick a few tasks for **Next**, and keep the notes you’ll need when you come back. Open **Review** when you want to choose something else. Each device keeps a local SQLite library. Work offline without an account or server.

**Development builds from source.** The Mac app and iPhone preview are available to build. Linux can host sync and agent access. Backup and restore are still being tested. Keep a separate copy of important work.

[Get started](#setup) · [Mac](desktop/README.md) · [iPhone](ios/README.md) · [Linux](server/linux/README.md) · [Why Next?](PHILOSOPHY.md)

![All tasks on Mac with the kitchen window measurements and two new notes](docs/workspace.png)

## Setup

See the [illustrated installation guide](https://tlivings.github.io/next-app/) or open [docs/index.html](docs/index.html) from your checkout.

| I want to | Start here |
| --- | --- |
| Try Next on my Mac | [Build and launch](#run-on-macos), then [capture your first task](#a-first-pass-through-next) |
| Use an iPhone | [Sign a preview](ios/README.md#install-on-your-iphone) or [try Simulator](ios/README.md#try-simulator) |
| Connect devices | [Pair a Mac](sync/README.md#add-your-own-device), [pair an iPhone](ios/README.md#pair-with-a-computer) or [share one project](sync/README.md#share-just-one-project) |
| Host sync on Linux | [Start fresh](server/linux/README.md#start-fresh-on-linux) or [transfer an existing library](server/linux/README.md#move-an-existing-library-to-linux) |
| Give an agent access | [Connect locally](server/README.md#connect-codex) or [invite a remote agent](server/README.md#invite-an-agent) |

## Run on macOS

Install [rustup](https://rustup.rs/) and the macOS developer tools (`xcode-select --install` if needed). Clone once, then run `make run` from the checkout root. It builds, signs locally and opens `desktop/target/Next.app` using the [pinned Rust toolchain](desktop/rust-toolchain.toml).

```sh
git clone https://github.com/tlivings/next-app.git
cd next-app
make run
```

Quit any running copy first. The default library is `~/Library/Application Support/GTD/tasks.sqlite3`. Opening an older library can upgrade it beyond what earlier builds can read.

To try Next with a fresh library, run this instead from the repository root. The temporary directory is for testing only.

```sh
cd desktop
cargo build --locked --bin gtd
GTD_DB="$(mktemp -d)/tasks.sqlite3" target/debug/gtd
```

## A first pass through Next

| What you want to do | How |
| --- | --- |
| Quick entry | Press **⌃⌥⌘N** from any app while Next is running. Type a title, optionally choose **Area…** or **Project…**, then press Return. Change the shortcut in **Settings → This device**. |
| Add a task where you are | Use **⌘N** or **+**. The current project, area, Next or Reminders view sets the starting context. |
| Choose what to work on | Click the row arrow or press **⌘↑** to toggle Next. Set a reminder to bring a task back on a particular day. |
| Save context | Type at the bottom of task details or a [conversation in Notes](docs/conversations.png). Press **Return** to add a note or **Shift+Return** for a new line. You can still add notes after completion. |
| Finish a task | Click its circle or press **⌘Return** with the task selected. Find it again in **More → Completed**. |
| Find something to work on | Open [Review](desktop/README.md#review-and-rediscovery) to scan five tasks. Press **→** to keep, **←** to drop, **↑** to send to Next or **⌘Z** to undo. |

By default, three days of inactivity take a task out of Next. After 14 days it moves to **Maybe Later**, where you can restore it. A pending reminder protects it from automatic shelving. Adjust either interval in **Settings → Library** on Mac or **View settings → App settings → Task automation** on iPhone. The same screen lets a whole-library owner review and change auto-deletion for dropped and completed tasks.

**Find a detail.** Press ⇧⌘F to [search the library](desktop/README.md#search-the-library), including notes on completed tasks. Use ⌘F within a view.

**Catch up.** Press ⇧⌘A and choose Unseen to [review agent updates](desktop/README.md#catch-up-on-activity) by task. Only explicit review clears them.


## MCP and agent access

Connect Codex or another Model Context Protocol (MCP) client without pairing devices. Start with one project and read-only access. Ask it to find open questions in task notes. With Edit, an agent can also capture tasks and add attributed progress notes.

| Where the agent runs | Connection |
| --- | --- |
| Same Mac as the main library | [Local stdio](server/README.md#connect-codex) with a project key, or [Streamable HTTP](server/README.md#local-streamable-http) for a persistent endpoint |
| Another computer | [Private invitation](server/README.md#invite-an-agent) with its own token and owner approval |
| Linux main device | [Separate service identities or stdio over trusted SSH](server/linux/README.md#separate-agent-identities-on-the-authority) |

**Settings → Agents** lets you invite a client to one project or the entire library. Whole-library access includes private notes, unfiled tasks and future projects. Edit applies to every task in scope. [Verify the handle and permissions](server/README.md#test-the-connection) before sharing work.

[Optional Codex notifications](desktop/README.md#codex-notifications) let Codex ask whether to start an assigned task. It waits for your reply.

## Working on Next

- **Contributors** can start with the [source map and tests](CONTRIBUTING.md), then explore [planning and engineering records](planning/README.md) or the [roadmap](planning/ROADMAP.md).
- **Agents using Next** should start with the [agent workflow](AGENT_GUIDE.md). For delegated server setup, follow the [VPS guide](server/linux/README.md#agent-setup).
- **Coding agents changing this repository** should read [AGENTS.md](AGENTS.md).

## License

The [Next iOS Personal Use License](ios/LICENSE) lets you fork the iPhone app, modify it, and build and sign it for your own devices. You need Trevor Livingston’s written permission before submitting it to an app store or sharing builds with others, even for free.

Everything else in Next, including the Mac app, core, sync, server and MCP tools, is licensed under the [MIT License](LICENSE). Third-party dependencies retain their own licenses.
