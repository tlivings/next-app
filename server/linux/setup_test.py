"""Exercise both install paths with local binaries, isolated homes and no systemd or SSH."""
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import handoff
import manage


class Setup(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.home = Path(home.name)
        self.root = self.home / ".local/share/next-main"
        self.db = self.root / "current/data/main.db"
        self.mac = self.home / "tasks.sqlite3"
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            self.port = str(listener.getsockname()[1])
        self.binary = Path("sync/target/debug/gtd-sync").resolve()
        self.tools = self.home / "dist/release"
        self.tools.mkdir(parents=True)
        for crate, name in [("sync", "gtd-sync"), ("server", "gtd-server")]:
            (self.tools / name).symlink_to(Path(crate, "target/debug", name).resolve())

    def install(self, *args):
        run = sp.run

        def built(command, **kwargs):
            if command[0] != "cargo":
                return run(command, **kwargs)

        with patch.dict(os.environ, HOME=str(self.home)), patch.object(manage, "units", self.home / "units"), \
                patch.object(manage, "ctl"), patch.object(manage, "healthy"), patch.object(sp, "run", built), \
                patch.object(sys, "argv", ["manage.py", "main", *args, "--ip", "127.0.0.1", "--sync", self.port]):
            cwd = Path.cwd()
            try:
                os.chdir(self.home)
                manage.main()
            finally:
                os.chdir(cwd)

    def cli(self, path, *args):
        return sp.check_output([self.binary, *args], env=dict(os.environ, GTD_DB=str(path)), text=True)

    def test_new(self):
        self.install("new")
        info = json.loads(self.cli(self.db, "inspect"))
        self.assertEqual(info["role"], "active")
        self.assertEqual(info["open_projects"], [{"id": "personal", "name": "Personal"}])
        with self.assertRaises(SystemExit):
            self.install("new")
        self.assertEqual(info, json.loads(self.cli(self.db, "inspect")))

    def test_move(self):
        self.install("prepare", "--project", "p")
        self.assertFalse(self.db.exists())
        self.cli(self.mac, "init", "p", "Work")
        self.cli(self.mac, "capture", "p", "task", "Original")
        journal = self.home / "journal"
        journal.mkdir(mode=0o700)
        args = SimpleNamespace(host="loopback", name="main", binary=self.binary, db=self.mac, interrupt_after=None)
        server = None

        def remote(command, body=b""):
            nonlocal server
            if command.startswith("python3 -B tools/manage.py"):
                if server is None:
                    server = sp.Popen([self.binary, "serve", "127.0.0.1:" + self.port],
                                      env=dict(os.environ, GTD_DB=str(self.db)), stdout=sp.PIPE)
                    self.addCleanup(server.stdout.close)
                    self.addCleanup(server.wait, timeout=5)
                    self.addCleanup(server.terminate)
                    self.assertTrue(server.stdout.readline().startswith(b"Listening on"))
                return
            return sp.check_output(command, shell=True, cwd=self.root, input=body,
                                   env=dict(os.environ, GTD_DB=str(self.db)))

        def upload(source, destination):
            shutil.copyfile(source, self.root / destination)

        with patch.object(handoff, "args", args, create=True), patch.object(handoff, "journal", journal, create=True), \
                patch.object(handoff, "remote", remote), patch.object(handoff, "upload", upload):
            self.db.touch()
            with self.assertRaises(sp.CalledProcessError):
                handoff.transfer()
            self.assertFalse((journal / "binding").exists())
            self.db.unlink()
            handoff.transfer()
            handoff.transfer()
        saved, = journal.glob("backup-*/tasks.sqlite3")
        self.assertIn("Original", self.cli(saved, "list"))
        self.assertEqual(json.loads(self.cli(self.mac, "inspect"))["role"], "replica")
        self.assertEqual(json.loads(self.cli(self.db, "inspect"))["role"], "active")
        self.assertEqual(self.cli(self.mac, "list"), self.cli(self.db, "list"))


if __name__ == "__main__":
    unittest.main()
