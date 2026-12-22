# Linux main device

[Start fresh](#start-fresh-on-linux) · [Move from Mac](#move-an-existing-library-to-linux) · [Upgrade](#upgrade-and-recover) · [Recover a transfer](#if-interrupted) · [Agent setup](#agent-setup)

Use a dedicated Linux account with systemd user services, Python 3.10+, SQLite with STRICT support, Rust and a C compiler. Each installation owns a sync unit, a base MCP unit, one more unit per additional editor, a private release directory and independent credentials. Never point it at another installation's files or use it to promote a replica.

Use the same checkout on both hosts. See the [illustrated setup guide](../../docs/index.html#setup). Use **new** for a fresh library or **prepare** for [an existing Mac library](#move-an-existing-library-to-linux). Both build from the checkout root, detect the Linux Tailscale IPv4 address (override with `--ip`) and use ports 19142 for sync and 18788 for loopback MCP. For prebuilt binaries use [install](#build-and-install) or [reserve](#manual-handoff). Add `--invitations` for [agent invitations](#invitation-gateway).

## Automatic iPhone notifications

Use an active Linux authority running this revision of `gtd-sync serve … --maintenance` and a [push-enabled iPhone](../../ios/README.md#automatic-notifications) paired with whole-library owner access. Existing installations need the updated sync binary. No extra listening port is required. The sender currently supports the development APNs sandbox only.

Complete the [private sender setup](#send-a-sandbox-push) on the Linux account running sync. Use the current `apns-probe.mjs` from this release, which also accepts a generic alert message. You can skip the clipboard test for automatic registration. Set up one private directory per deployment. Create `~/.config/next-apns/config.json` with mode 600. Replace these examples with absolute paths and your own identifiers.

```json
{
  "team": "ABCDE12345",
  "key_id": "12345ABCDE",
  "topic": "com.example.my-next",
  "key": "/home/user/.config/next-apns/AuthKey_12345ABCDE.p8",
  "runtime": "/home/user/.bun/bin/bun",
  "sender": "/home/user/.local/share/next-apns/apns-probe.mjs"
}
```

Run `systemctl --user edit next-lab-sync` with your own deployment name. Add the following drop-in, save it, then run `systemctl --user restart next-lab-sync` and `python3 -B server/linux/manage.py lab check` using the same deployment name.

```ini
[Service]
Environment=NEXT_APNS_DIR=%h/.config/next-apns
```

Open Next on the phone and enable a category. Registration uses the authenticated sync connection. The worker keeps device tokens and delivery positions in private `devices.json` alongside the config. Never print this file or copy it into source, support logs or a library export. Verify the directory is mode 700 and key and registry are 600. Turn all three categories off while connected to remove this phone. Revoking its owner grant also stops future alerts. After an authority transfer, configure the new sender and reopen the phone app.

For a first check, schedule a new timed reminder a few minutes ahead on an isolated paired library, sync, then lock the phone. Check `journalctl --user -u next-lab-sync` for provider acceptance and verify the actual banner separately. The sender combines changes found in a single pass, records attempts before posting and does not repost uncertain sends. Existing activity and already-due reminders are skipped on initial registration. An unreachable phone may miss a sandbox alert.

## Send a sandbox push

This optional [one-shot sender](../apns-probe.mjs) runs independently of sync and MCP. It sends only “Next push test” to Apple’s sandbox. It needs outbound HTTPS to `api.sandbox.push.apple.com`, an accurate clock and Bun on Linux. No inbound endpoint or service restart is needed.

1. Complete the [iPhone probe](../../planning/IOS_VERIFICATION.md#apns-sandbox-probe) through the Apple console test. Use your own development team and bundle ID.
2. In [Apple Developer Keys](https://developer.apple.com/account/resources/authkeys/list), enable Apple Push Notifications service for a new key. Choose **Sandbox** and **Topic Specific** for that App ID. Record the Key ID and [download the private key once](https://developer.apple.com/help/account/keys/create-a-private-key). Keep an encrypted recovery copy outside the checkout.
3. On the Mac, use a trusted SSH destination whose host key you have verified. Set the variables below to your values. Run from the checkout root. These commands assume a fresh configuration, a standard Bun installation and an existing private user account on Linux. Stop on any error.

```sh
PROBE_HOST=user@your-host
TEAM_ID=ABCDE12345
KEY_ID=12345ABCDE
BUNDLE_ID=com.example.my-next
download="$HOME/Downloads/AuthKey_$KEY_ID.p8"
key="AuthKey_$KEY_ID.p8"
chmod 600 "$download"
mkdir -m 700 -p "$HOME/.config/next-apns"
mv -n "$download" "$HOME/.config/next-apns/$key" && test ! -e "$download"
ssh "$PROBE_HOST" 'umask 077; mkdir -p ~/.config ~/.local/share && mkdir -m 700 ~/.config/next-apns ~/.local/share/next-apns'
scp server/apns-probe.mjs server/apns-probe.test.mjs "$PROBE_HOST:.local/share/next-apns/"
ssh "$PROBE_HOST" 'cd ~/.local/share/next-apns && ~/.bun/bin/bun test apns-probe.test.mjs'
scp "$HOME/.config/next-apns/$key" "$PROBE_HOST:.config/next-apns/"
ssh "$PROBE_HOST" "chmod 600 ~/.config/next-apns/$key && stat -c '%a %U' ~/.config/next-apns ~/.config/next-apns/$key"
```

Check for modes 700 and 600 and the intended owner. These are plaintext files. Other processes under that account and administrators can read them. Use a separate account if you need isolation from other services. Keep keys out of app bundles, shared backups, repositories and agent configuration. Revoke a compromised key in Apple Developer and provision a replacement.

Relaunch the probe and choose **Copy token**. With Universal Clipboard enabled, lock the phone and run the following on the Mac within two minutes. Only do this when the clipboard contains the intended token. The local filter checks for a single hexadecimal value. The sender reads it from standard input and does not save it.

```sh
pbpaste | awk 'NR==1 && /^[[:xdigit:]]+$/ && length%2==0 {t=$0} END {if(NR==1 && t!="") print t; else exit 1}' |
  ssh -T "$PROBE_HOST" "~/.bun/bin/bun ~/.local/share/next-apns/apns-probe.mjs $TEAM_ID $KEY_ID $BUNDLE_ID ~/.config/next-apns/$key"
```

Check APNs acceptance, lock screen display and tap separately. The alert expires immediately if the phone is unreachable. For `BadDeviceToken`, register again and check that the signed app uses development APNs. For `DeviceTokenNotForTopic`, compare the bundle ID with the signed app. For `InvalidProviderToken`, check the key, team, scope and host clock. The probe does not subscribe the phone to future events.

## Start fresh on Linux

Follow [network setup](#network-setup). Run `python3 server/linux/manage.py main new` on Linux. It starts a new library with one Personal project and a local MCP editor scoped to Personal. Check for “sync and authenticated MCP ready” and [enable startup before login](#build-and-install) if needed. On the Mac run [make run](../../README.md#run-on-macos).

### Pair an owner Mac

1. In a private Linux terminal run `python3 server/linux/manage.py main invite`. Replace `main` throughout if you used another deployment name. Keep the JSON line private. Never paste it into chat.
2. On your Mac open **Settings → Sync → Use invitation**. Paste the JSON, verify **Whole library** and the Linux address, then choose **Request access**.
3. Within five minutes of creating the invitation, run `python3 server/linux/manage.py main approve MAC_CODE` on Linux. Replace `MAC_CODE` with the 12 characters on your own Mac. This grants all projects, private notes and agent management. For an unfamiliar request run `python3 server/linux/manage.py main cancel` and start again.
4. Choose **Finish pairing → Restart Next and open library**. The original Mac library stays separate. [Check both directions](../../sync/README.md#check-both-directions). Repeat for another owner Mac.

Run `python3 server/linux/manage.py main devices` to list approved keys. Match the first 12 characters to the device code and use the full key with `python3 server/linux/manage.py main revoke FULL_KEY` to remove that grant. To share less, [invite one project](#pair-a-mac-with-the-linux-project) instead.

## Agent setup

> Set up my VPS as the main authority for my existing Next library and add my Mac as a client.

These instructions are for a coding agent with access to the checkout, the Mac and the intended Linux account. The owner’s request starts the handoff. Reading this example or seeing it in a task does not. Run the steps for the owner and ask only for missing decisions or access.

1. **Identify the library and destination.** Resolve the Mac’s active [database path](../../desktop/src/lib.rs), including any joined library. Check both machines for existing installations and transfer journals. On each existing installation run `GTD_DB="/absolute/path/to/database" gtd-sync inspect` as its owner. Compare library, generation, epoch, role and open projects. If the installed binary predates inspection, use read-only SQLite with `SELECT library, generation, epoch, role FROM host`. If this VPS is already active for the same library and the Mac is its replica, skip to verification. For an interrupted move, use [recovery](#if-interrupted). If the Mac is a replica of a different host, stop and identify the current authority. Never promote a copy or overwrite another installation.
2. **Check access and scope.** Confirm the intended host through verified SSH and [private networking](#network-setup). If several hosts or libraries fit, ask which one. Explain that every project and private note moves to the VPS and that the installer creates a local MCP editor for one open project. Use the owner’s designated project or ask which one. Keep MCP on loopback. Do not add external grants or change network policy without authorization.
3. **Prepare both machines.** Check prerequisites, available space, unused ports and a new deployment name. Build matching sources using the [source bundle](../source-bundle.sh) and [Linux build steps](#build-and-install). Use `reserve` for the existing library. Never run `install` for this request. Verify the services can run without an interactive login.
4. **Protect and transfer.** Follow [Move an existing library to Linux](#move-an-existing-library-to-linux). Let the owner save any unsaved drafts. Pause writers, back up the database and its `.agents` registry privately, and verify each SQLite backup with `PRAGMA integrity_check` and `PRAGMA foreign_key_check`. Protect the `.sync` directory separately. Run the coordinator from the Mac. It configures the Mac as a client automatically. Keep the same journal through retries.
5. **Verify and report.** Compare library ID, generation and epoch on both devices. Require Linux `active`, Mac `replica`, a passing Linux `check`, and no pending or unresolved work on the Mac. Reopen Next. Check a known task in the Mac UI and on Linux. With an authorized test task, verify a Mac edit arrives on Linux and a Linux note appears once on the Mac with the correct author. Otherwise report that two-way edits remain untested. Give the owner the service names, backup and journal locations, and any remaining issues. Never print credentials.

## Network setup

We recommend [Tailscale](../../sync/README.md#private-network) for an encrypted connection with stable addresses. Start it before the sync service. Replace `100.90.80.70` throughout with the Linux machine’s own `tailscale ip -4` result. Allow the Mac to reach the sync port (TCP 19142 by default, 19143 in the manual handoff example). For SSH access, use the Linux Tailscale address as `HOST` and allow SSH only from trusted machines.

Keep MCP on loopback. Use an SSH tunnel or [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve) for private HTTPS. Keep bearer authentication enabled. No public port forwarding is needed.

## Build and install

From the checkout root on Linux, or from a freshly extracted [source bundle](../source-bundle.sh), build both locked crates into one directory. Choose a reachable interface for encrypted sync. The MCP listener stays on IPv4 loopback.

```sh
export CARGO_TARGET_DIR="$PWD/dist"
cargo build --locked --release --manifest-path sync/Cargo.toml
cargo build --locked --release --manifest-path server/Cargo.toml
python3 server/linux/manage.py lab install dist/release v1 --ip 100.90.80.70
loginctl show-user "$USER" -p Linger
python3 server/linux/manage.py lab check
```

The installer requires an unused deployment name and ports. It creates `~/.local/share/next-lab` and enables `next-lab-sync` and `next-lab-mcp` under the current user. Both restart automatically. To start before login the user manager must run at boot. Check for `Linger=yes`. Account administrators can enable this with `loginctl enable-linger USER`. The installer leaves account policy alone.

### Pair a Mac with the Linux project

For the new `lab` installation, use the same IP as above. The service is already hosting. Run on Linux as the installation owner.

```sh
cd "$HOME/.local/share/next-lab"
export GTD_DB="$PWD/current/data/main.db"
current/gtd-sync invite kitchen 100.90.80.70:19142
```

Send `$GTD_DB.sync/invite.json` privately to the Mac. Choose **Settings → Sync → Use invitation**, paste it and choose **Request access**. On Linux run `current/gtd-sync pending`. Compare the project and complete key on both machines. If they match, run `current/gtd-sync approve VERIFIED_PUBLIC_KEY` with that key within five minutes.

On the Mac choose **Finish pairing** and restart into the joined library. On Linux run `current/gtd-sync capture kitchen check-sync "Check sync"` once. Add a note to that task on the Mac. Run `current/gtd-sync list` on Linux and check for the title and a note count of 1. Return to the checkout root for management commands.

## Invitation gateway

1. For a new deployment add `--invitations` to `install` or `reserve`. For an existing `lab` with updated binaries, add a line `GTD_AGENT_GATEWAY=1` to `~/.local/share/next-lab/token.env`. Preserve its other entries. Run `systemctl --user restart next-lab-mcp` and `python3 server/linux/manage.py lab check`. Substitute your deployment name throughout.
2. The listener is local to Linux. For a trusted Mac with SSH access, run the following on the Mac and leave it open during setup and use. Replace `USER@HOST` and use the installation’s MCP port in both places (18788 for lab, 18789 in the handoff example).

   ```sh
   ssh -N -L 127.0.0.1:18788:127.0.0.1:18788 USER@HOST
   ```

3. From a **whole-library owner** desktop, open **Settings → Agents → Refresh** and [invite an agent](../README.md#invite-an-agent). A project-only pairing cannot manage agents. For a single project client you can also use `http://127.0.0.1:18788/mcp` with the deployment’s `GTD_MCP_TOKEN` via a trusted credential provider. That route shares one identity. Never distribute the internal agent key.

For a private HTTPS endpoint instead of SSH, set `GTD_MCP_HOST` to the exact hostname and port in the same environment file, restart the unit and proxy `/agents/claim` and `/agents/mcp` to the local listener preserving Host. Advertise only one gateway per library.

## Upgrade and recover

Use the same account. Stop any additional writers, including operator CLI commands and ad hoc stdio servers. Keep an independent protected backup before an upgrade. Allow space for another full copy. Build the new binaries, then run the updated manager from the new checkout with an unused release label.

```sh
python3 server/linux/manage.py lab upgrade dist/release v2
python3 server/linux/manage.py lab check
```

The manager serializes upgrades, stops all units for that installation, checks both SQLite files and copies the whole data directory. It upgrades schema 36 to 37 on the candidate copy or verifies an existing schema 37 library, exercises its encrypted listener with an unapproved identity, checks authenticated MCP reads and denials on ephemeral loopback ports, verifies integrity and compares identity files. Only then does it atomically replace `current`. A failed candidate leaves the previous selection intact. All managed units restart on either outcome.

If the operator process dies while services are stopped, inspect `readlink current`, then run `systemctl --user start next-lab-sync next-lab-mcp` and start any additional editor units such as `next-lab-mcp-codex`. Repeat the check. After activation, preserve all new writes. Repair the selected release or upgrade forward. Never run an earlier copy alongside the current authority. An older data directory is stale and may contain revoked credentials. Restrict access to all copies. This procedure does not implement point-in-time disaster recovery.

## Isolated verification

From the checkout root, build the debug binaries with `cargo build --locked --manifest-path sync/Cargo.toml` and `cargo build --locked --manifest-path server/Cargo.toml`. Run `python3 -B server/linux/setup_test.py` for fresh installation and transfer with local substitutes for systemd, builds and SSH. Run `python3 -B desktop/sync_trial.py --owner` for owner invitations, refusal, Rune pairing, offline edits and revocation over loopback.

To test invitations on a disposable Linux installation, build the Mac sync CLI and run `python3 -B desktop/agent_trial.py USER@HOST REMOTE_BUNDLE REMOTE_BIN_DIR SYNC_IP` from the checkout root. Supply a current source bundle and release binaries on Linux. This uses SSH forwarding on 18796 and sync port 19149. It stops its own services and retains the test stores.

On a Mac with verified SSH access and the release CLI built, run from the checkout root. Use these commands only with a disposable server. They issue an invitation, approve a Mac replica and write synthetic records. Keep the same private Mac directory across upgrades to test replay.

```sh
(cd sync && cargo build --locked --release)
trial=$(mktemp -d)
python3 -B server/linux/bench.py USER@HOST lab sync/target/release/gtd-sync "$trial"
python3 -B server/linux/bench.py USER@HOST lab sync/target/release/gtd-sync "$trial" --events
python3 -B server/linux/bench.py USER@HOST lab sync/target/release/gtd-sync "$trial" --recover-isolated
```

The last command explicitly restarts and then force-stops both test processes. It checks automatic recovery, authorized reads, denial, SQLite integrity, replay of a task and an attributed note, and delivery of a queued Mac edit exactly once. To exercise failed startup on Linux, provide a fresh candidate directory containing the new `gtd-sync` and a copy of `/usr/bin/false` named `gtd-server`. Expect upgrade failure and verify the previous label with `check`.

The timing run measures six spaced captures in each direction from initiating the write to observing its ID, including CLI launch, the SSH tunnel for HTTP and repeated reads with a 15 ms delay. It excludes initial pairing and desktop rendering. Compare runs on the same network. The sample is too small to estimate tail latency.

## Move an existing library to Linux

**Quick path from the checkout root.** Use this for a standalone Mac and a fresh Linux destination. Verify SSH host identity and noninteractive login, follow [network setup](#network-setup), quit Next, pause other writers and keep a separate verified backup. This transfers every project and private note. The Mac rejoins automatically. Switching back to an existing replica is planned.

1. Mac · `python3 server/linux/handoff.py --projects` lists open projects from the default library or `GTD_DB`. Choose one ID for the Linux MCP editor.
2. Linux · `python3 server/linux/manage.py main prepare --project PROJECT_ID` reserves the empty destination. Replace the ID. Skip `new` and pairing.
3. Mac · `python3 server/linux/handoff.py USER@HOST` uses that SSH destination, builds the CLI, checks the target and saves a verified SQLite backup with any agent registry and device directory in the private `.handoff` journal beside the database. [If interrupted](#if-interrupted), repeat this same command.
4. Linux · `python3 server/linux/manage.py main check`. Verify [two-way sync](../../sync/README.md#check-both-directions) after reopening Next.

### Manual handoff

Use this owner CLI with a standalone source and a **new** destination. This transfers every project and private record. The new HTTP MCP account has edit access to one designated open project. Both operating system accounts must be trusted. Verify the SSH host key independently and use a reachable sync address. Reserve unused ports. The project pairing invitation cannot authorize a transfer.

1. Close the source desktop and pause outside writers. Verify a private SQLite backup of the library and its local registry, and protect the installation keys separately. Do not launch a backup as an authority. Keep enough free space for staging. Resolve outstanding notification attempts and withdrawals.
2. On Linux run the two release builds under [Build and install](#build-and-install) with `CARGO_TARGET_DIR` set as shown. Skip `install`. On the Mac [find an open project ID](../README.md#connect-from-this-checkout) using the read-only query. On Linux set `PROJECT_ID` to the copied ID and reserve a fresh name, substituting the reachable Linux IP. This creates disabled units and a private directory. It does not create an active database.

```sh
python3 server/linux/manage.py main reserve dist/release v1 --ip 100.90.80.70 --sync 19143 --mcp 18789 --project "$PROJECT_ID"
```

3. On the source, set `GTD_DB` to the absolute library path. Use a new private journal for this move. The [coordinator](handoff.py) requires Python 3.9+ with SQLite STRICT support. The destination uses Linux coreutils.

```sh
(cd sync && cargo build --locked --release)
python3 -B server/linux/handoff.py USER@HOST main sync/target/release/gtd-sync "$GTD_DB" "$GTD_DB.handoff"
GTD_DB="$GTD_DB" sync/target/release/gtd-sync status
```

4. On Linux run `python3 server/linux/manage.py main check`. Verify the same library ID, one active writer, matching epochs, SQLite integrity, and a settled replica. Reopen the source app. Its original path and agent registry stay in place. Keep the private journal, checkpoint files, and both device directories protected. They contain full library data. Never use the disposable recovery harness against this installation.

### If interrupted

Rerun the identical coordinator command with the **same journal** and release directory. Keep the app closed until it finishes. Look up `SELECT role,epoch FROM host` read-only on both devices if status is uncertain.

| Source role | Recovery |
| --- | --- |
| Active | No release occurred. Resolve the preflight failure and retry. |
| Frozen | Retry, or cancel on the source with `GTD_DB="$GTD_DB" sync/target/release/gtd-sync handoff cancel`. Cancellation revokes the reserved grant. Retire that journal and destination before a new move. |
| Released | Resume forward. The proof is durable on the source. It can be resent even if the target already activated. Never restore an older writer. |
| Replica | Resume to finish configuring the return route and initial pull. Check the paired state and pending edits. |

If the journal, installation keys or required release evidence are lost, keep the writers fenced and investigate in isolation. Returning authority to an existing replica needs a separate handoff. Newly installed main sync services run the shared inactivity and retention policies. Linux does not relay timed notifications to macOS.

### Reproduce interruption checks

Build the debug sync and server binaries. From the repository root run `python3 -B sync/handoff_test.py sync/target/debug/gtd-sync server/target/debug/gtd-server`. This uses disposable databases, cancellation, repeated messages, authenticated agent writes, termination and forced exit.

For a **disposable** two-host installation only, initialize a test source, reserve a fresh test destination, then repeat the coordinator command with `--interrupt-after freeze`, `prepare`, `release`, `activate` and `follow` in order. Each invocation exits 75 between the completed operation and its journal entry. Confirm write rejection while frozen or released. Run once more without interruption. Verify an offline edit from the former source and an attributed MCP note from Linux appear once on both machines.

## Separate agent identities on the authority

Use the [manager](manage.py) to register a separate agent with edit access to the configured project. Use one unique handle and unused loopback port per agent. The external host is an exact allowlist entry. The manager does not publish a network route.

```sh
python3 server/linux/manage.py main add-agent codex --host machine.tailnet.ts.net:8789 --port 18792
python3 server/linux/manage.py main check
```

The agent key stays in the release data directory. The separate bearer token and expected Host live in the deployment's private `codex.env`. Keep credentials out of the checkout. A Tailscale operator can enable the private HTTPS endpoint with `tailscale serve --bg --https=8789 http://127.0.0.1:18792`. Clients use the exact configured HTTPS host and port with the path `/mcp` and this agent's bearer token. Never share the internal agent key.

For Codex with an existing trusted SSH login, use stdio directly on Linux. Replace the host, deployment name and project ID in the checkout's ignored `.codex/config.toml`. This requires the same account that owns the installation. An SSH login grants account-level access, so use scoped HTTP for clients without that trust.

```toml
[mcp_servers.gtd]
command = "/usr/bin/ssh"
args = ["-T", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=30", "USER@HOST", 'cd ~/.local/share/next-main && export GTD_DB="$PWD/current/data/main.db" && exec flock -sn sessions.lock current/gtd-server PROJECT_ID --key-file current/data/codex.key --write']
startup_timeout_sec = 15
```

Reconnect Codex and verify the handle, project ID and edit permission with `get_access`. Close SSH MCP sessions before upgrades. Their shared lock prevents an upgrade from leaving a writer on an old database. The manager checks and restarts all registered HTTP units together during upgrades. Keep the project's previous local registration separately for manual offline use.
