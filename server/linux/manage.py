"""Install or upgrade one isolated Next project under the current Linux account."""
import argparse
import fcntl
import ipaddress
import json
import os
from pathlib import Path
import re
import secrets
import select
import shutil
import socket
import sqlite3
import subprocess as sp
import time
from contextlib import closing, contextmanager
from probe import Client

os.umask(0o077)
units = Path.home() / ".config/systemd/user"


def ctl(*args):
    sp.run(["systemctl", "--user", *args], check=True)


def run(release, binary, *args):
    return sp.run([release / binary, *args], env=dict(os.environ, GTD_DB=str(release / "data/main.db")),
                  check=True, timeout=60)


def stage(root, source, label):
    dest = root / label
    dest.mkdir()
    for binary in ["gtd-server", "gtd-sync"]:
        shutil.copyfile(source / binary, dest / binary)
        (dest / binary).chmod(0o700)
    return dest


def activate(root, release):
    link = root / ("next-" + secrets.token_hex(6))
    link.symlink_to(release.name)
    link.replace(root / "current")
    fd = os.open(root, os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def unit(root, name, command, mcp, token="token.env"):
    env = f"EnvironmentFile={root}/{token}" if mcp else ""
    path = root / "current"
    file = units / (name + ".service")
    with file.open("x") as stream:
        stream.write(f"""[Unit]
Description=Next {name}
StartLimitIntervalSec=0

[Service]
Type=exec
UMask=0077
NoNewPrivileges=yes
WorkingDirectory={path}/data
Environment="GTD_DB={path}/data/main.db"
{env}
ExecStart={path}/{command}
Restart=always
RestartSec=3
TimeoutStopSec=15

[Install]
WantedBy=default.target
""")


def check_data(release):
    data = release / "data"
    for name in ["main.db", "main.db.agents", "main.db.sync/state", "agent.key"]:
        if not (data / name).is_file():
            raise RuntimeError(f"Missing {name}")
    for name in ["main.db", "main.db.agents"]:
        with closing(sqlite3.connect(data / name)) as db:
            if db.execute("PRAGMA integrity_check").fetchall() != [("ok",)] or db.execute("PRAGMA foreign_key_check").fetchone():
                raise RuntimeError(f"Invalid snapshot of {name}")


def client(root, port, file="token.env"):
    token = (root / file).read_text().splitlines()[0].split("=", 1)[1]
    return Client(port, token).start()


def healthy(root, config):
    for _ in range(60):
        try:
            with socket.create_connection((config["ip"], config["sync"]), timeout=1):
                pass
            result = client(root, config["mcp"]).call("list_tasks")
            if result["project_id"] != config["project"]:
                raise RuntimeError("Unexpected MCP project")
            for agent, port in config.get("agents", {}).items():
                api = client(root, port, agent + ".env")
                if api.call("list_tasks")["project_id"] != config["project"]:
                    raise RuntimeError("Unexpected agent project")
            return
        except OSError:
            time.sleep(0.2)
    raise RuntimeError("Listener unavailable")


def add_agent(root, args, config):
    agent = args.agent
    if not re.fullmatch("[a-z][a-z0-9_]{0,31}", agent) or agent in ("token", "agent"):
        raise ValueError("Choose a distinct agent handle")
    if not re.fullmatch("[a-zA-Z0-9.-]+:[0-9]+", args.host) or not 1 <= int(args.host.split(":")[1]) <= 65535:
        raise ValueError("Expected a hostname and port")
    if not 1024 <= args.port <= 65535:
        raise ValueError("Expected an unprivileged port")
    name = root.name + "-mcp-" + agent
    release = root / "current"
    key = release / "data" / (agent + ".key")
    env = root / (agent + ".env")
    if agent in config.get("agents", {}) or (units / (name + ".service")).exists() or env.exists() or key.exists():
        raise RuntimeError("Agent already configured")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", args.port))
    run(release, "gtd-server", config["project"], "--register", agent, "--key-file", key, "--write")
    env.write_text("GTD_MCP_TOKEN=" + secrets.token_hex(32) + "\nGTD_MCP_HOST=" + args.host + "\n")
    command = f'gtd-server {config["project"]} --key-file {key.name} --write --http {args.port}'
    unit(root, name, command, True, env.name)
    config.setdefault("agents", {})[agent] = args.port
    temp = root / "config.new"
    temp.write_text(json.dumps(config))
    temp.replace(root / "config.json")
    ctl("daemon-reload")
    ctl("enable", "--now", name)


def install(root, args, names):
    if any((units / (name + ".service")).exists() for name in names):
        raise RuntimeError("Unit name already in use")
    ip = ipaddress.IPv4Address(args.ip)
    if ip.is_unspecified or ip.is_multicast:
        raise ValueError("Choose a specific local interface")
    config = dict(ip=str(ip), sync=args.sync, mcp=args.mcp, project=args.project)
    for host, port in [(str(ip), args.sync), ("127.0.0.1", args.mcp)]:
        if not 1024 <= port <= 65535:
            raise ValueError("Choose a non-privileged TCP port")
        with socket.socket() as sock:
            sock.bind((host, port))
    tools = root / "tools"
    tools.mkdir()
    for filename in ["probe.py", "manage.py", "recovery.py"]:
        shutil.copyfile(Path(__file__).with_name(filename), tools / filename)
    release = stage(root, args.source, args.label)
    data = release / "data"
    data.mkdir()
    if args.action == "install":
        run(release, "gtd-sync", "init", args.project, args.title)
    (root / "config.json").write_text(json.dumps(config))
    gateway = "GTD_AGENT_GATEWAY=1\n" if args.invitations else ""
    (root / "token.env").write_text("GTD_MCP_TOKEN=" + secrets.token_hex(32) + "\n" + gateway)
    activate(root, release)
    units.mkdir(exist_ok=True, parents=True)
    unit(root, names[0], f"gtd-sync serve {ip}:{args.sync} --maintenance", False)
    unit(root, names[1], f"gtd-server {args.project} --key-file agent.key --write --http {args.mcp}", True)
    ctl("daemon-reload")
    if args.action == "install":
        start(root, config, names)


def start(root, config, names):
    release = root / "current"
    data = release / "data"
    run(release, "gtd-sync", "migrate")
    key = data / "agent.key"
    if not key.exists():
        run(release, "gtd-server", config["project"], "--register", "linux-editor", "--key-file", key, "--write")
    check_data(release)
    ctl("enable", "--now", *names)
    healthy(root, config)


@contextmanager
def candidate_service(release, root, cmd):
    env = dict(os.environ, GTD_DB=str(release / "data/main.db"))
    if cmd[0] == "gtd-server":
        env["GTD_MCP_TOKEN"] = (root / "token.env").read_text().splitlines()[0].split("=", 1)[1]
    proc = sp.Popen([release / cmd[0], *cmd[1:]], cwd=release / "data", env=env,
                    stdout=sp.PIPE, stderr=sp.STDOUT, text=True)
    try:
        if not select.select([proc.stdout], [], [], 10)[0]:
            raise RuntimeError("Candidate startup timed out")
        match = re.search(r"127[.]0[.]0[.]1:(\d+)", proc.stdout.readline())
        if not match:
            raise RuntimeError(f"Candidate {cmd[0]} failed startup")
        yield int(match[1])
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def validate_candidate(release, root, config):
    run(release, "gtd-sync", "migrate")
    with candidate_service(release, root, ["gtd-sync", "serve", "127.0.0.1:0"]) as port:
        run(release, "gtd-sync", "probe", f"127.0.0.1:{port}")
    args = ["gtd-server", config["project"], "--key-file", "agent.key", "--write", "--http", "0"]
    with candidate_service(release, root, args) as port:
        if client(root, port).call("list_tasks")["project_id"] != config["project"]:
            raise RuntimeError("Candidate has the wrong project")
    check_data(release)


def upgrade(root, args, names, config):
    current = (root / "current").resolve(strict=True)
    candidate = stage(root, args.source, args.label)
    try:
        ctl("stop", *names)
        check_data(current)
        shutil.copytree(current / "data", candidate / "data")
        validate_candidate(candidate, root, config)
        for name in ["agent.key", "main.db.sync/state"]:
            if (candidate / "data" / name).read_bytes() != (current / "data" / name).read_bytes():
                raise RuntimeError(f"Unexpected identity change in {name}")
        activate(root, candidate)
    finally:
        ctl("start", *names)
        healthy(root, config)
        print("Serving", (root / "current").resolve().name)


def build(args):
    if not args.ip:
        if not shutil.which("tailscale"):
            raise SystemExit("Start Tailscale or supply --ip with the private Linux IPv4 address.")
        args.ip = sp.check_output(["tailscale", "ip", "-4"], text=True).strip()
    ipaddress.IPv4Address(args.ip)
    for crate in ["sync", "server"]:
        sp.run(["cargo", "build", "--locked", "--release", "--target-dir", "dist",
                "--manifest-path", f"{crate}/Cargo.toml"], check=True)
    args.source = Path("dist/release")
    args.label = "v1"
    args.action = "install" if args.action == "new" else "reserve"


def pair(root, config, args):
    command = ["list" if args.action == "devices" else args.action]
    if args.action == "invite":
        command.append(f"{config['ip']}:{config['sync']}")
    elif args.action == "approve":
        command.append(args.code)
    elif args.action == "revoke":
        command.append(args.key)
    try:
        run(root / "current", "gtd-sync", "owner", *command)
    except sp.CalledProcessError as error:
        raise SystemExit(error.returncode) from None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("name")
    commands = parser.add_subparsers(dest="action", required=True)
    for action, description in [
        ("new", "Build and start a fresh library on Tailscale"),
        ("prepare", "Build and reserve a destination for an existing Mac library"),
        ("install", "Install a new library from prebuilt binaries"),
        ("reserve", "Reserve a transfer destination with prebuilt binaries"),
        ("upgrade", "Install a new release on an existing deployment"),
    ]:
        command = commands.add_parser(action, help=description)
        from_source = action in ("new", "prepare")
        if not from_source:
            command.add_argument("source", type=Path)
            command.add_argument("label")
        if action != "upgrade":
            command.add_argument("--ip", required=not from_source)
            command.add_argument("--invitations", action="store_true")
            command.add_argument("--sync", type=int, default=19142)
            command.add_argument("--mcp", type=int, default=18788)
            command.add_argument("--project", required=action == "prepare",
                                 default="personal" if from_source else "kitchen")
            command.add_argument("--title", default="Personal" if from_source else "Kitchen")
    add = commands.add_parser("add-agent")
    add.add_argument("agent")
    add.add_argument("--host", required=True)
    add.add_argument("--port", required=True, type=int)
    commands.add_parser("start")
    commands.add_parser("check")
    commands.add_parser("invite", help="Print a private whole-library invitation for your Mac")
    approve = commands.add_parser("approve", help="Grant full owner access to your Mac")
    approve.add_argument("code", help="Verification code from Settings → Sync on your Mac")
    commands.add_parser("cancel", help="Cancel the pending whole-library invitation")
    commands.add_parser("devices", help="List paired owner device keys")
    commands.add_parser("revoke", help="Revoke a paired owner device").add_argument("key")
    args = parser.parse_args()
    for value in [args.name, getattr(args, "label", "v"), getattr(args, "project", "p")]:
        if not re.fullmatch("[a-zA-Z0-9][a-zA-Z0-9_-]*", value):
            parser.error("Use a simple identifier")
    root = Path.home() / ".local/share" / ("next-" + args.name)
    names = [root.name + "-" + role for role in ["sync", "mcp"]]
    if args.action not in ("new", "prepare", "install", "reserve") and not (root / "config.json").is_file():
        parser.error("Deployment not found. Check the name or use new for a fresh library.")
    if args.action in ("new", "prepare"):
        if root.exists():
            parser.error("Deployment already exists. Use check or choose another name.")
        build(args)
    if args.action in ("install", "reserve"):
        root.mkdir(parents=True)
    with (root / "lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if args.action in ("install", "reserve"):
            install(root, args, names)
            if args.action == "reserve":
                print("Reserved. Run handoff.py on the Mac to transfer the library.")
                return
        else:
            config = json.loads((root / "config.json").read_text())
            if args.action in ("invite", "approve", "cancel", "devices", "revoke"):
                return pair(root, config, args)
            if args.action == "add-agent":
                add_agent(root, args, config)
            names.extend(root.name + "-mcp-" + agent for agent in config.get("agents", {}))
            if args.action == "start":
                start(root, config, names)
            if args.action == "upgrade":
                with (root / "sessions.lock").open("a") as sessions:
                    fcntl.flock(sessions, fcntl.LOCK_EX | fcntl.LOCK_NB)
                    upgrade(root, args, names, config)
            healthy(root, config)
        ctl("is-enabled", *names)
        ctl("is-active", *names)
        print(root, (root / "current").resolve().name, "sync and authenticated MCP ready")
        if args.action == "install":
            print(f"To pair your Mac with the whole library, run python3 {root}/tools/manage.py {args.name} invite")


if __name__ == "__main__":
    main()
