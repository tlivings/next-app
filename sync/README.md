# Sync Next across devices

Each device saves work to its own SQLite library. One **main device** puts changes in order. You can edit offline and sync when it’s reachable again.

- [Sync a Mac with Linux](#mac-and-linux) to keep the library available while the Mac sleeps.
- [Pair an iPhone](../ios/README.md#pair-with-a-computer) by scanning a code from a trusted Mac.
- [Pair another Mac](#add-your-own-device) for everything, including private notes and agent settings.
- [Share one project](#share-just-one-project) to limit what another installation receives.
- [Connect an agent](../server/README.md) if you only need MCP access. You can skip device pairing.

**Already set up?** As the local owner, run `GTD_DB="/absolute/path/to/tasks.sqlite3" gtd-sync inspect` against the active file. It shows the library ID, open projects, device grants and sync state. An `active` device is the main one. A `replica` is a client. For other roles, check [handoff recovery](../server/linux/README.md#if-interrupted).

`inspect` includes `replica_scope` and `sync_health`. A null health means the stored state alone cannot establish a current result. Only a live pass can establish Synced. Pending edits, conflicts and refusals remain visible in `replica`.

## Private network

**We recommend Tailscale.** It gives devices [stable addresses](https://tailscale.com/docs/concepts/ip-and-dns-addresses) and [encrypts traffic end to end](https://tailscale.com/docs/reference/connection-types). You can keep sync and MCP ports off the public internet.

1. Connect both machines to the same Tailscale network. Find the main device’s Tailscale IPv4 address in the app or with `tailscale ip -4`. Use that address for the sync listener and invitation.
2. Review [Tailscale access rules](https://tailscale.com/docs/reference/examples/grants). The [default policy](https://tailscale.com/docs/reference/examples/acls) allows all devices on the network to connect. Restrict access to the devices and TCP ports you need. Check for broader rules that still allow access.
3. Check the address shown on the joining device before requesting access. Still compare codes or keys in Next. Network access alone grants no library permissions. [Remote MCP](../server/README.md#start-the-gateway) also requires its own credentials.

On a Mac hosting for the first time, **Automatic** may choose Wi-Fi. To specify the address, open **Share just one project**, enter the Mac’s Tailscale IPv4 and an unused port in **Automatic** (for example, `100.90.80.70:9142`). For whole-library pairing, choose **Hide project sharing** without inviting a project, then **Add device**. Next reuses an existing listener if one is already configured. If the invitation shows a LAN address, it won’t automatically switch to Tailscale.

## Mac and Linux

[Start fresh on Linux](../server/linux/README.md#start-fresh-on-linux) to create a new library and invite your Mac as a whole-library owner. Joining keeps any previous Mac library separate.

With the checkout and SSH access, a coding agent can follow the [VPS setup guide](../server/linux/README.md#agent-setup). Ask it to make your VPS the main authority and add your Mac as a client.

In the [Mac and Linux setup](../planning/ROADMAP.md#live-project-trial), Linux is the main device. The Mac keeps a local copy. A Linux agent can update a task while the Mac is closed. The Mac receives that update when it reconnects.

- **My tasks are on the Mac.** Follow the [whole-library handoff](../server/linux/README.md#move-an-existing-library-to-linux). Back up first. Reserve a new Linux destination, transfer the main role, then reopen Next on the Mac. The Mac is already paired.
- **I want to try it first.** [Install a sample Linux library](../server/linux/README.md#build-and-install), then [invite the Mac to one project](../server/linux/README.md#pair-a-mac-with-the-linux-project). This leaves your existing Mac library separate.

## Desktop

Joining saves the remote identity before requesting approval. If the reply is lost, reopen the joining device and check for approval. The old library stays selected until the joined replica is ready and you select it. An interruption before selection leaves the old library usable. Pairing never transfers authority.

Install the same [build of Next](../README.md#run-on-macos) on both Macs. Keep Next running on both. Use the same private network or a VPN that lets the new Mac reach the main device. Back up important data first. **Pairing leaves the two original libraries separate.** It opens a new copy on the joining Mac. It won’t merge existing tasks or change which device is main.

### Add your own device

Open **Settings → Sync** on both Macs.

1. **Mac with your tasks** — Under **Sync my whole library**, choose **Add device → Copy invitation**. A paired owner Mac can also request an invitation from the main device.
2. **New Mac** — Choose **Use invitation**. Paste the invitation privately within five minutes. Check that it says **Whole library** and shows the expected main device address. Choose **Request access**.
3. **First Mac** — Compare the code with the new Mac. Use **Refresh** if needed. Choose **Codes match · Approve** only if both codes match and you own both devices.
4. **New Mac** — Choose **Finish pairing → Restart Next and open library**. Sync starts automatically. [Check both directions](#check-both-directions).

### Share just one project

1. **Main Mac** — In **Settings → Sync**, choose **Share just one project**. Use the [Tailscale address](#private-network) or leave Automatic for a local network. Click **Invite** beside the project, then **Copy invitation**. For a Linux main device, [create the invitation on Linux](../server/linux/README.md#pair-a-mac-with-the-linux-project).
2. **Joining Mac** — Open **Settings → Sync → Use invitation**, paste within five minutes, check the project and address, then choose **Request access**.
3. **Main Mac** — Compare the **full public key** with the joining Mac. Leave the agent handle blank for device access alone. Only if the keys match, choose **Keys match · Approve**.
4. **Joining Mac** — Choose **Finish pairing**, then restart into the paired library. [Check both directions](#check-both-directions) using a task in the shared project.

### Check both directions

On the first Mac create a task called “Check sync” in a shared project. On the second Mac open that task and add a note. Check that the first Mac shows the note exactly once. For a Linux main device, use [the project list](../server/linux/README.md#pair-a-mac-with-the-linux-project) to compare the title and note count.

The [sidebar dot](../desktop/README.md#sync-status) shows connectivity. Look for a **green check** beside it and no pending changes or conflicts in **Settings → Sync**. Click the badge to request a pass.

| If you see… | Try this |
| --- | --- |
| No request or an expired invitation | Check the main device is awake and hosting. Check the address from the joining device. Create a fresh invitation and compare again. Never approve an unfamiliar code or key. |
| An empty or different library | Check **Settings → Sync**. Use **Open paired library on relaunch** or **Use original library on relaunch**, then restart. Each original path supports one joined library at `<original-path>.sync/joined.db`. |
| Amber clock | Keep both copies running and reconnect to the main device. Offline changes survive a restart. |
| Red exclamation | Inspect **Settings → Sync**. For a title conflict choose **Keep main version** or **Use or edit draft → Save resolved title**. Reapply other disputed edits separately. |

Pausing hosting cancels open invitations. After revoking a device, keep hosting until it reconnects to learn of the revocation. External copies can’t be recalled. Sync is separate from backup.

## Headless setup

For an existing Mac library use the [owner handoff](../server/linux/README.md#move-an-existing-library-to-linux). The commands below create a **new test project** on two machines. For background services that survive reboot, use the [Linux installer](../server/linux/README.md#build-and-install).

Build from the repository root on each machine. Use a separate shell for each device and keep it open.

```sh
cargo build --locked --manifest-path sync/Cargo.toml
export PATH="$PWD/sync/target/debug:$PATH"
```

## Connect

**Main machine** — Replace the example IP with its Tailscale IPv4 or another reachable private address. Keep the listener running. Use one worker per database.

```sh
export GTD_DB="$(mktemp -d)/main.db"
endpoint=100.90.80.70:9142
gtd-sync init kitchen Kitchen
gtd-sync serve "$endpoint" &
```

Wait for “Listening on” before creating the invitation.

```sh
gtd-sync invite kitchen "$endpoint"
```

Transfer `$GTD_DB.sync/invite.json` privately to the other machine. It contains a one-use secret. A new invitation replaces a pending one. The optional `--qr` flag writes the same secret to `invite.svg`. The CLI takes decoded JSON.

**Second machine** — Replace the invitation path. The destination database must be new.

```sh
export GTD_DB="$(mktemp -d)/replica.db"
gtd-sync join kitchen < /private/path/to/invite.json
```

**Main machine** — Run `gtd-sync pending` and compare the project and full public key with the second machine’s output. Within five minutes, set `peer` to that key and run **one** approval command. Choose the second only if this device will also run a local agent named Boxbot.

```sh
peer='VERIFIED_PUBLIC_KEY'
gtd-sync approve "$peer"
# Or, instead of the preceding command:
# gtd-sync approve "$peer" --agent boxbot
```

**Second machine** — Fetch the first snapshot, check status and start the watcher.

Current watchers request `WaitForChange` after a completed pass. A `Quiet` reply renews the wait if the local database is unchanged and no work remains pending. A local wake, an authority change or a retry starts another pass. Older clients still receive `Awake` for `Wait`. If a peer cannot handle the newer request, the watcher reconnects and polls periodically before trying again.

```sh
gtd-sync once
gtd-sync status
gtd-sync watch
```

Stop the watcher before running another manual `once`. Restart both workers after reboot with their original `GTD_DB` paths. On the main machine, `gtd-sync revoke "$peer"` denies further exchanges. The disconnected replica retains project data until it reconnects, removes those rows and stops.

## Agent handoff

After approving `--agent boxbot`, stop the foreground watcher and use the same replica shell, or use a second terminal with the same `GTD_DB` and PATH. Build the [MCP server](../server/README.md) and register a fresh key on the replica. This example grants editing.

```sh
cargo build --locked --manifest-path server/Cargo.toml
export PATH="$PWD/server/target/debug:$PATH"
```

```sh
gtd-server kitchen --register Boxbot --key-file "$HOME/boxbot-test.key" --write
gtd-server kitchen --key-file "$HOME/boxbot-test.key" --write
```

Give the second command to the stdio client with the replica’s GTD_DB. Keep the watcher running for sync. The replica rejects anonymous sessions and unapproved handles. Assignment and mentions convey no access. Agents check `list_tasks` with `assigned_to` set to `me` and `list_mentions`. Read the task before editing. Reuse identical operation IDs and arguments only when retrying. A pending result is local. Acknowledge a mention after addressing it. Read state on the paired replica is local to that installation. Owner review stays separate.

## Resolve a conflict

On the replica run `gtd-sync conflicts`. Inspect each original command, its key and the current title. Use the exact actor and operation ID from that key. Choose one action:

```sh
gtd-sync resolve "$actor" "$operation" keep
gtd-sync resolve "$actor" "$operation" rename "Current title" "Agreed title"
```

Keep accepts the main version. Rename submits a new owner edit only if the displayed title still matches. A newer concurrent edit can cause another dispute. Other kinds of conflict currently support keeping the main version and reapplying changes separately.

## Reproduce the trial

[Architecture diagram](architecture.png) · [Interactive version](architecture.html)

From the repository root, build the sync and server debug binaries. Run `python3 sync/trial.py` for loopback. To run across machines, build the same source tree remotely and use `python3 sync/trial.py USER@HOST /absolute/checkout/sync/target/debug/gtd-sync LOCAL_BIND_IP`. This requires verified SSH access and a reachable temporary TCP port. The test prints the private directories it leaves for inspection. It stops its own workers. Expected failures include unregistered and unapproved agent access and the revoked worker exit.

For the Rune controls run `python3 desktop/sync_trial.py` on a Mac. For a remote main device use `python3 desktop/sync_trial.py USER@HOST /absolute/checkout/sync/target/debug/gtd-sync REMOTE_BIND_IP`. These trials create disposable libraries.

The CLI trial checks invitation misuse, separate MCP registrations, assigned work, offline edits across server sessions, conflicting renames, idempotent notes, two-way mentions, local acknowledgements, owner review isolation and revocation with queued work. It uses real stdio MCP calls with synthetic tasks. Set `GTD_QR_DECODER=sync/qr_decode.py` with Pillow and zxing-cpp installed to independently decode the optional SVG during the test.

The current limit is 8 MiB per serialized message, including the first snapshot. Device private keys live in the private `.sync` directory alongside the database. Keep this directory and local agent credentials private. This trial assumes trusted local operating system accounts. The owner handoff generates separate Ed25519 signing keys in this directory. They are private local files without hardware-backed storage.
