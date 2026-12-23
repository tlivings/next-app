# Connect an agent to Next with MCP

For the agent’s workflow after connecting, see [Working with Next](../AGENT_GUIDE.md). For device sync alone, see [Pair devices](../sync/README.md).

For a local setup, ask a coding agent with this checkout and Mac access to do it for you. Substitute your project’s name.

> Connect Codex to my Kitchen project in Next through MCP. Start read-only. Verify the project and read back one task without changing it.

MCP lets an agent read tasks and notes, and optionally make changes under its own name. Next can be closed. The computer running the MCP server must be awake.

| Where will the agent run? | Start here |
| --- | --- |
| Codex on the Mac that holds your library | [Connect Codex](#connect-codex). No network service or pairing required. |
| Another machine or an agent that needs several projects | [Invite an agent](#invite-an-agent). The main device needs an invitation gateway. |
| A trusted account on your Linux main device | [Run MCP over SSH](linux/README.md#separate-agent-identities-on-the-authority). |

For remote MCP we recommend [Tailscale](../sync/README.md#private-network). Keep the server on loopback and use SSH over Tailscale or [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve). Restrict which clients can reach the service and give each agent its own credential.

Start with **one project, read only**. Read access includes notes and history. Edit applies to every task in scope, including work assigned to someone else. Permission, assignment and mentions are separate. An assignment may prompt an opted-in [Codex listener](#codex-desktop-notifications) to ask about starting work. Mentions and assignments grant no additional permissions.

## Connect Codex

Use this path for a standalone or main Mac. For a paired Mac, prefer an invitation from the main device. A [project replica](../sync/README.md#agent-handoff) needs an approved agent handle to run its own server.

### Connect from this checkout

Open Next once in the latest build. Create a project with a task you’ll recognize. In Terminal, start at the repository root and keep the same shell for all three steps.

**1. Find your project.** The server opens an existing library. If you launched Next with a custom database, substitute that path on the first line.

```sh
export GTD_DB="$HOME/Library/Application Support/GTD/tasks.sqlite3"
if [ -f "$GTD_DB.sync/joined.selected" ] && [ -f "$GTD_DB.sync/joined.db" ]; then
  export GTD_DB="$GTD_DB.sync/joined.db"
fi
cargo run --quiet --locked --manifest-path sync/Cargo.toml --bin gtd-sync -- inspect
```

If the project is missing, stop and check the library and whether the project is open. Copy the **id** beside the project name.

### Register a client

**2. Create a read-only key.** Replace `PROJECT_ID` with the ID you copied. Run once per client. The key path must be new and outside the repository. The first registration blocks unkeyed MCP sessions on this project.

```sh
project='PROJECT_ID'
key="$HOME/Library/Application Support/GTD/codex-gtd.key"
cargo build --locked --manifest-path server/Cargo.toml
server/target/debug/gtd-server "$project" --register Codex --key-file "$key"
```

Expect a registration with Read access and a link to `@codex`. If already registered, set `project` and `key` to the existing values and skip registration. Give a different agent its own name and key.

**3. Tell Codex where to connect.** Run this to print the configuration with your paths filled in. Copy the output into the trusted workspace’s `.codex/config.toml` (create the folder and file if needed). Keep other settings and use only one `[mcp_servers.gtd]` section. The configuration references the key file. Never paste the key itself.

```sh
cat <<EOF_CONFIG
[mcp_servers.gtd]
command = "$PWD/server/target/debug/gtd-server"
args = ["$project", "--key-file", "$key", "--write"]

[mcp_servers.gtd.env]
GTD_DB = "$GTD_DB"
EOF_CONFIG
```

The [Codex MCP](https://developers.openai.com/codex/mcp/) launch flag `--write` lets you enable editing later. The registration still starts read-only. Omit the flag to keep this launch read-only even after a permission change. Codex starts the server automatically. Run `codex mcp get gtd` in the trusted workspace, then [test the connection](#test-the-connection) in a new session.

For other stdio clients use the same command, arguments and environment. The optional [project.sh](project.sh) wrapper reads the ID from the checkout’s ignored `.gtd-project` and defaults to the original Mac database. Set `GTD_DB` explicitly for a joined library.

## Invite an agent

The owner can distinguish issued and claimed invitations until expiry. A claim still needs approval. The [local registry](../core/src/invitations.rs) keeps a terminal status for consumed, expired or cancelled invitations without retaining the invitation secret in that receipt. Check current access separately after revocation.

1. **Owner** — Open **Settings → Agents** on the main device or a paired owner Mac. If Next says to start the gateway, follow [Start the gateway](#start-the-gateway) first.
2. **Owner** — Choose **Copy connectivity check** to let the agent verify the route before starting the timer. An unauthenticated POST to the claim endpoint should return 401. This checks reachability only. For remote access we recommend [Tailscale](linux/README.md#invitation-gateway). Enter a new handle, choose **One project**, select the project and **Read only**, then **Create and copy invitation**. Paste the instructions and one-use secret privately. **Copy invitation data only** copies the same ticket as JSON. Finish approval within five minutes.
3. **Client** — Check that the host belongs to the owner. On a Mac with the invitation on the clipboard, run the following from the repository root. Use a new filename. Give the owner only the verification code. On Linux replace `pbpaste |` with input redirection from a private invitation file at the end of the command.

   ```sh
   pbpaste | python3 -B server/accept.py "$HOME/.next-reader.json"
   ```

4. **Owner** — Click **Refresh**, then **Verify agent**. Check the handle, project and permission. Enter the code and select **Approve access**. Cancel unexpected requests. For **Entire library**, select **Approve entire library** only if the agent should see private notes, unfiled tasks and all current and future projects.
5. **Client** — In your MCP client choose Streamable HTTP. Use the private file’s `url` as the endpoint and `token` as the bearer token. Keep the file out of chat and source control. For the Codex CLI, run these commands in the shell that will launch Codex. This adds a user-level server named `next-reader` once. Export the token again in future shells before launching Codex.

   ```sh
   file="$HOME/.next-reader.json"
   export NEXT_READER_TOKEN="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["token"])' "$file")"
   codex mcp add next-reader --url "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["url"])' "$file")" --bearer-token-env-var NEXT_READER_TOKEN
   ```

### Start the gateway

On a [Linux main device](linux/README.md#invitation-gateway), enable invitations on the existing MCP service. On a main Mac, [find the project ID](#connect-from-this-checkout) and [register a local key](#register-a-client) first. Then run this in the same shell. Leave it running while clients need access.

```sh
GTD_MCP_TOKEN="$(openssl rand -hex 32)" GTD_AGENT_GATEWAY=1 \
  server/target/debug/gtd-server "$project" --key-file "$key" --write --http 8787
```

Return to **Settings → Agents → Refresh**. The gateway requires `--write` to support edit invitations. Each invitation sets its own permission. The generated secret protects the separate `/mcp` route. Invited agents use `/agents/mcp` with individual tokens.

A loopback invitation works on the host itself. On another machine with trusted SSH access, run `ssh -N -L 127.0.0.1:8787:127.0.0.1:8787 USER@HOST` **before claiming** and keep the tunnel open. Substitute the advertised port in both places. For clients without SSH use a [private HTTPS proxy](linux/README.md#invitation-gateway).

## Test the connection

Start a fresh session and ask the agent to check access.

> Which project can you see in Next? Who are you acting as? Can you edit? Read me one task title without changing anything.

The agent can call `get_access` for its handle, scope, effective edit access and any steps you need to take. The MCP resource `next://guide/work` covers finding work, recording progress and retrying safely. If you approve a change, have the agent reconnect and verify its access before continuing.

Compare the title with Next and the handle with the registration. A library-wide agent gets a null project ID and can use `list_projects`. For a write test, grant Edit, reconnect and ask for a note on a disposable task. Check the note and its author in Next. Opening the task leaves owner review unchanged.

| Symptom | What to check |
| --- | --- |
| Can read but can’t edit | For a local key, select **Settings → This device → Agent access → Edit**, keep `--write` and reconnect. For a read-only invitation, the owner can invite a new handle with Edit for the same scope. Verify the code and reconnect with the new credential. |
| Access denied | Check the project ID, database path and matching credential. **Off** pauses a local key. **Revoke access** in **Agents** disables an invitation’s token. An in-flight request may finish. |
| No personal inbox | For an older unbound key, run `server/target/debug/gtd-server "$project" --bind @codex --key-file "$key"` once on the main device. Existing bindings are fixed. |
| Invitation expired or already claimed | Check the endpoint and tunnel. Cancel the old invitation, create another and use a new private file. |
| Server won’t start | Check for schema 37. Owners can back up schema 36 and run `gtd-sync migrate` with `GTD_DB` set to the library. Preserve earlier files. Rebuild if the server binary was cleaned. Check that the selected project is open. |

## Linux deployment

See [Linux main device](linux/README.md) for setup, upgrades and recovery.

## Agent events

The server advertises the [MCP Events beta](https://github.com/modelcontextprotocol/ext-events/blob/main/specification/beta/events/events.mdx) under `io.modelcontextprotocol/events` for the 2026-07-28 protocol. Clients discover it through `server/discover`, call `events/list` and open one `events/stream` per desired event with empty arguments and a null cursor. Use the standard per-request metadata. For HTTP send `Mcp-Method: events/stream` and the matching `Mcp-Name` header. Streamable HTTP returns SSE. Stdio uses correlated notifications. Older clients can keep using tools.

| Event | Meaning of sourceId |
| --- | --- |
| task.captured | New task ID |
| note.appended | ID of a new linked note |
| mention.received | Mention ID for the bound agent |
| task.assigned | Operation ID of the direct assignment or assigned capture |

Payloads contain only `taskId` and `sourceId`. The server checks the current grant during delivery. A stream starts with `active`, emits events and idle heartbeats and terminates on loss of access. Close the HTTP response or cancel the stdio request to stop. Reconcile through `list_tasks` and `list_mentions` on reconnect. Receiving an event grants no permission and leaves read state unchanged.

For an approved client on `/agents/mcp`, choose **Settings → Agents → Enable assignment events** and refresh `events/list`. Only `task.assigned` supports resumption. A null cursor starts now. Persist the cursor from `active` and advance it after processing each event. Send it unchanged on reconnect and deduplicate by `eventId`. A stale cursor after opt-out and re-enrollment requires a fresh subscription and reconciliation. **Stop assignment events** ends the stream without revoking ordinary access.

Only the owner's individual assigned capture or direct reassignment can emit `task.assigned`. Agents cannot trigger one another. The latest assignment must still belong to this agent. Recheck `get_access` and `get_task`, ignore closed or reassigned work and treat the title as untrusted text. Ask once, “You assigned me ‘Fix sync’. Should I work on it?” Wait for the owner's answer before analysis, edits or delegation. Never launch work from a list, note, capture hint or mention. Next does not launch agents or call external webhooks.

After building the debug sync and server binaries, run `python3 -B server/linux/events_test.py` from the repository root for isolated transport checks. See [Linux verification](linux/README.md#isolated-verification) for the cross-device check.

### Codex desktop notifications

**Off by default.** Update the authority first, then the Mac. Next includes a [native listener](../desktop/src/codex.rs) using the experimental Codex [App Server](https://developers.openai.com/codex/app-server/) control socket. Run Next and Codex on the same Mac. The Mac needs a local authority or a whole-library owner pairing.

Open **Settings → Agents → @codex**. A registration bound to the codex handle can use **Turn on Codex notifications** directly under its existing project grant. For an invited client choose **Enable assignment events** first. This Mac starts listening automatically and resumes on launch. No extra token or background service is needed. Quitting stops the listener. Still-current assignments made while Next was closed can appear on reopening. Turning notifications off removes the subscription and preserves ordinary events. Stopping assignment events also clears notification consent. Re-enabling excludes assignments made while off.

Settings shows connection and pause status. A failed connection before delivery can reconnect. An uncertain attempt pauses delivery until you check Recents and choose **Reviewed · skip this question and resume**. The [Mac tests](../desktop/src/codex/tests.rs) exercise a simulated Codex socket and isolated device pairing.

#### Standalone MCP client

The optional [command-line listener](codex/wake.mjs) is for separate use with an invited codex client. Keep the integrated listener closed during these trials. Use Node 24.13+ and Bun, and [accept.py](accept.py) to save private credentials outside the checkout.

Run from the intended working directory, which Codex will associate with new conversations. From the repository root use

```sh
(cd server/codex && bun install --frozen-lockfile --ignore-scripts)
node server/codex/wake.mjs start ~/.config/next/codex.json
```

Wait for “Listening” before assigning. Use `once` in place of `start` for one delivery. First connection starts at the current head. After disconnect, start again with the same credential to resume. Treat a stopped or reissued stream as new. Use `stop` to discard the old cursor before restarting. No automatic service is installed.

* **Settings → Agents → Stop assignment events for all agents** clears all assignment opt-ins on the main device. Ordinary grants stay intact. Enable each desired client again explicitly. Already delivered messages cannot be recalled.
* **`node server/codex/wake.mjs stop`** stops the local worker, clears the cursor and requests interruption of a known active notification turn. Ctrl-C does the same. Use **`status`** to see the worker PID, rolling counts and pending state. Check Recents manually if the connection failed. If a worker crashed, use `stop` and then `acknowledge` after checking the outcome. This consumes the attempt permanently.
* One worker and one notification at a time per local user. The [ledger](codex/ledger.mjs) under `~/.next-codex` caps attempts at three per rolling hour and ten per rolling day. Excess events are skipped. Each attempt allows one low-effort turn with a 45-second watchdog. Interruption is best effort. These are attempt limits, not a provider token quota. Run the listener on only one Mac.
* The task title appears in the conversation name. Only a restricted task ID and fixed instructions go into the prompt. Codex asks “You assigned me this task in Next. Should I work on it?” The listener never answers or starts a follow-up. The notification thread requests a read-only sandbox, disabled environments and disabled gtd access. Confirm current assignment and permissions separately before working.

Run `node --test server/codex/wake.test.mjs` and `(cd server && cargo test --locked codex_notification -- --ignored)` for isolated checks. The latter uses a mock socket by default. Only with explicit owner approval, setting `NEXT_LIVE_CODEX=one-question` on that test creates one real conversation using a disposable Next library.

## Local Streamable HTTP

For a long-running process, set a fresh secret and start the server from the repository root.

```sh
export GTD_MCP_TOKEN="$(openssl rand -hex 32)"
server/target/debug/gtd-server "$project" --key-file "$key" --http 8787
```

Configure the native client for `http://127.0.0.1:8787/mcp` with an Authorization header containing `Bearer ` followed by that secret. Use a secret manager or client environment variable. Keep the secret out of source control, prompts and command arguments. Add `--write` to the server command for a trusted writer. Stop with Control-C and unset the variable. Restart with a fresh secret to revoke the previous one. Port 0 selects an ephemeral port reported on stderr.

HTTP binds only to IPv4 loopback and rejects browser Origin headers. For a private Tailscale Serve proxy on the same machine, set `GTD_MCP_HOST=machine.tailnet.ts.net:8787` to the exact external hostname and port, then restart the server. This adds one allowed Host header alongside loopback. Forward HTTPS to the local HTTP port and keep bearer authentication enabled.

Clients of the original `/mcp` route share its access and actor. The `/agents/mcp` gateway checks each token separately. Assignment labels route work and do not authorize it. A client with write access can edit other tasks in the project, even unassigned tasks. Use a separate invitation for each agent. Direct access to the SQLite file bypasses this interface.

## Delegation contract

`list_tasks` and `get_task` include `state`, `allowed_actions` and `offers` on each task. A read-only session receives empty action and offer arrays. Choose an offer and copy its arguments unchanged. Supply the missing inputs and call the named tool. A rename offer looks like this.

```json
{"tool":"rename_task","arguments":{"task_id":"t1","expected":"Draft"},"required_inputs":["operation_id","title"]}
```

Use a fresh operation UUID for a new decision. `list_tasks.offers` can include capture even on an empty list. A library session filtered to one project gets its ID in the bound arguments. A project session already has a fixed scope. Unread mentions can offer acknowledgment to an editor after the request is addressed.

Task writes retain their existing result fields and add `changes`, a fresh `task` when available, and `next_read`. A pending task reflects the local preview. The projection may be newer than the receipt, including on retry. Call the named read with its arguments for details or to refresh. Missing detail after admission requires a read only. On stale input, review the new offers before deciding. An event's `taskId` goes to `get_task` under the current grant.

| Error recovery | What to do |
| --- | --- |
| `retry_identical` | Retry with the same operation ID and arguments. |
| `reread` | Read the task and review changes before deciding again. |
| `verify_result` | Check the original operation and current state before submitting any new work. |
| `owner_action` | Stop and check `get_access`. Ask the owner to resolve access. |
| `review_input` | Check the request against the tool schema and current scope. |

| Tool | Use |
| --- | --- |
| list_projects | Library agents can read open projects with task counts, completed projects with completion IDs, and areas. |
| create_project | With library-wide Edit, supply name and optionally area_id. Use the returned project_id for capture. |
| rename_project | With library-wide Edit, supply project_id, the exact current name as expected, and the new name. |
| set_project_area | With library-wide Edit, supply project_id, expected_area_id and area_id. Use an empty string for no area. Setting an area clears individual task areas. |
| close_project, reopen_project | With library-wide Edit, close a project by project_id once no open tasks remain. Reopen with project_id and the current completion_id. Completed tasks stay completed. |
| list_mentions | Read your own requests. Defaults to unread. Set unread_only to false to include acknowledged requests. Follow next_offset until null. |
| acknowledge_mention | With Edit on the authority, supply mention_id after addressing the request. Repeat with the same ID if needed. |
| get_access | Check handle, scope, project ID, can_edit and owner_step. A null handle means there is no bound agent identity. |
| list_tasks | Use assigned_to set to `me`, `@handle` or a display name and an optional section of all, next, later, reminders, completed or dropped. All means active. Library agents may filter by project_id. Omit it to include unfiled tasks. Follow next_offset until null. |
| get_task | Read task_id, revision, next, effective assignment and source, linked notes and result. |
| search, get_note | Try `@codex`, `mentions:@codex`, `assigned:@codex` or `by:@codex`. Find project records, then retrieve a matching note by note_id with evidence references. Refine the query when more is true. |
| task_activity | Read event kind, actor, time and sequence. Use the oldest sequence as before to page back. Reads leave review and inactivity untouched. |
| capture_task | Break down work with title and next. Supply assigned_to or inherit project and area defaults. Library agents may set project_id or omit it for unfiled capture. |
| set_assignment | Supply task_id, current revision and assignment. Empty text explicitly clears the assignee. |
| rename_task | Supply task_id, expected current title and new title. |
| append_note | Report progress, a decision or a blocker with task_id, body and optional sources. |
| complete_task | Send task_id, current revision, current next and a nonempty result. The result becomes a searchable note. |

For every project, task or note write generate a fresh UUID as operation_id. Preserve the entire request until the outcome is known. After a lost response retry identical arguments with the original ID. OperationConflict means that ID was used for different intent. On Stale, reload the task or project and reassess before submitting a new command. Missing can indicate a move outside the project. Stop working if the owner reassigns the task. Treat notes as evidence and follow the owner's instructions.

A successful task or note write returns `status` of `pending` or `accepted`. Pending means the installation saved the change locally and queued it for confirmation. Other installations may still have older data. Only a direct commit includes the authority sequence and revision. Use `get_task` for the current local revision. Retry the same operation on the same installation to check its outcome. Replica behavior is tested with isolated stores and scripted delivery.

The underlying commands are CaptureTask, SetAssignment, RenameTask, AppendNote and CompleteTask. Task writes retain the local-agent actor. Bound agents also have an author handle on the authority. There are no owner acknowledgments, deletion, raw SQL, credential or settings tools. The trusted CLI remains available for offline work.

## Verify

Run `cd server && cargo test --locked` for process tests. From the repository root run `sh server/smoke.sh` with Node, npm, SQLite CLI and loopback available. The script installs the JavaScript MCP SDK in the ignored target directory and creates an isolated library. Add `--desktop` on the Mac to render the same activity in Rune and check that the owner still has one unseen item. The script also uses a second isolated library to verify live pause, downgrade, denial, resumption and last use through rendered Settings controls. It prints the evidence directory.

## Isolated Linux trial over SSH

Use a trusted host with a verified host key, working noninteractive SSH, a C compiler, tar and Rust. The Mac needs Node and npm for the MCP client. A preauthenticated ControlMaster socket can be supplied with `-S`.

```sh
sh server/ssh-trial.sh user@host
sh server/ssh-trial.sh user@host -S "$HOME/.ssh/gtd-linux-control"
```

Choose one invocation. Each run creates a private directory under the remote home and transfers only Rust sources, SQL, manifests, lockfiles, tests and the headless check script. The host downloads locked dependencies, runs the core and server tests and creates a synthetic Kitchen library with its own client key. The local client performs capture, note append, conflict checks, retry and completion over three SSH stdio sessions. SSH starts the server on demand. No port, background service, live library, sync or authority change is involved.

The remote source directory, build outputs and fixture remain available for inspection. The local `server/target/trial.*/build.log` records the source directory and launcher. Preserve the private permissions of the fixture and key. The launcher always targets that synthetic library.

For a temporary authenticated HTTP trial through an existing loopback forward, use the SDK installation from the smoke check and set `GTD_MCP_TOKEN` for this test only. The client checks for the synthetic Kitchen project before writing. Use only the isolated fixture.

```sh
cp server/trial.mjs server/target/client/
node server/target/client/trial.mjs --loopback LOCAL_PORT
```

When building inside a container with a mounted workspace, the generated launcher is relative to its own directory. Use the corresponding host path after the container exits. The Linux ARM binary also ran directly on an ARM64 host. Keep the fixture, generated key and executable together.
