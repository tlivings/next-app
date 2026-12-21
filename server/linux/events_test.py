"""Check MCP Events beta using the actual stdio and Streamable HTTP transports."""
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess as sp
import tempfile
import uuid
from probe import Client

VERSION = "2026-07-28"
EXT = "io.modelcontextprotocol/events"
SUB = "io.modelcontextprotocol/subscriptionId"


def message(method, number, **params):
    meta = {"io.modelcontextprotocol/protocolVersion": VERSION,
            "io.modelcontextprotocol/clientInfo": {"name": "events-check", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {"extensions": {EXT: {}}}}
    return dict(jsonrpc="2.0", method=method, id=number, params=dict(params, _meta=meta))


def post(port, token, method, number, **params):
    conn = HTTPConnection("127.0.0.1", port, timeout=5)
    headers = dict(Client(port, token).headers, **{"MCP-Protocol-Version": VERSION, "Mcp-Method": method})
    if "name" in params:
        headers["Mcp-Name"] = params["name"]
    conn.request("POST", "/mcp", json.dumps(message(method, number, **params)), headers)
    response = conn.getresponse()
    assert response.status == 200, (response.status, response.read())
    return response


def frame(response, expected, subscription):
    while True:
        line = response.readline()
        assert line, "Stream closed"
        if line.startswith(b"data:"):
            msg = json.loads(line[5:])
            assert msg.get("method") == "notifications/events/" + expected, msg
            assert msg["params"]["_meta"][SUB] == subscription, msg
            return msg["params"]


def exercise(port, token):
    info = json.load(post(port, token, "server/discover", 1))
    assert EXT in info["result"]["capabilities"]["extensions"], info
    result = json.load(post(port, token, "events/list", 2))
    names = [e["name"] for e in result["result"]["events"]]
    assert names == ["task.captured", "note.appended", "mention.received"]
    stream = post(port, token, "events/stream", 3, name=names[0], arguments={}, heartbeatMs=1000)
    assert frame(stream, "active", 3)["heartbeatMs"] == 1000
    frame(stream, "heartbeat", 3)
    api = Client(port, token).start()
    capture = dict(operation_id=str(uuid.uuid4()), title="Synthetic event", next=False)
    task = api.call("capture_task", **capture)["task_id"]
    event = frame(stream, "event", 3)
    assert event["data"] == {"taskId": task, "sourceId": task}
    stream.close()
    mentions = post(port, token, "events/stream", 4, name=names[2])
    frame(mentions, "active", 4)
    notes = post(port, token, "events/stream", 5, name=names[1])
    frame(notes, "active", 5)
    note = dict(operation_id=str(uuid.uuid4()), task_id=task, body="Private @boxbot check", sources=[])
    api.call("append_note", **note)
    api.call("append_note", **note)
    assert frame(notes, "event", 5)["data"] == dict(taskId=task, sourceId="agent-" + note["operation_id"])
    notes.close()
    mention = frame(mentions, "event", 4)
    assert mention["data"]["taskId"] == task and "Private" not in str(mention)
    mentions.close()
    assert api.call("list_mentions")["mentions"][0]["mention_id"] == mention["data"]["sourceId"]
    print("HTTP discovery, active, heartbeat, task, note and personal mention passed")
    return task


def stdio(server, env, port, token):
    with sp.Popen(server, env=env, text=True, stdin=sp.PIPE, stdout=sp.PIPE) as proc:
        def send(msg):
            print(json.dumps(msg), file=proc.stdin, flush=True)

        def receive():
            import select
            if not select.select([proc.stdout], [], [], 6)[0]:
                proc.kill()
                raise TimeoutError("stdio notification")
            return json.loads(proc.stdout.readline())

        send(message("server/discover", 1))
        assert EXT in receive()["result"]["capabilities"]["extensions"]
        send(message("events/stream", 2, name="task.captured"))
        assert receive()["method"] == "notifications/events/active"
        api = Client(port, token).start()
        task = api.call("capture_task", operation_id=str(uuid.uuid4()), title="Stdio wake", next=False)
        event = receive()
        assert event["params"]["data"]["taskId"] == task["task_id"]
        assert event["params"]["_meta"][SUB] == 2
        send(dict(jsonrpc="2.0", method="notifications/cancelled", params=dict(requestId=2)))
        send(message("events/list", 3))
        assert receive()["id"] == 3
        print("stdio opt-in, cross-process push and cancellation passed")


def run():
    repo = Path(__file__).resolve().parents[2]
    with tempfile.TemporaryDirectory() as tmp:
        db = Path(tmp) / "test.db"
        token = secrets.token_hex(32)
        env = dict(os.environ, GTD_DB=str(db), GTD_MCP_TOKEN=token)
        server = [repo / "server/target/debug/gtd-server", "kitchen", "--key-file", Path(tmp)/"test.key", "--write"]
        sp.run([repo / "sync/target/debug/gtd-sync", "init", "kitchen", "Kitchen"], check=True, env=env)
        sp.run(server + ["--register", "Boxbot"], env=env, check=True)
        proc = sp.Popen(server + ["--http", "0"], env=env, stderr=sp.PIPE, text=True)
        try:
            port = int(proc.stderr.readline().split(":")[-1].split("/")[0])
            exercise(port, token)
            stdio(server, env, port, token)
            invalid = message("events/stream", 6, name="task.captured")
            client = Client(port, token)
            client.headers.update({"MCP-Protocol-Version": VERSION, "Mcp-Method": "events/stream"})
            client.post(invalid, expected=400)
            client.headers["Mcp-Name"] = "note.appended"
            client.post(invalid, expected=400)
            stream = post(port, token, "events/stream", 7, name="task.captured")
            frame(stream, "active", 7)
            with sqlite3.connect(str(db) + ".agents") as access:
                access.execute("UPDATE control SET enabled=0")
            assert frame(stream, "terminated", 7)["error"]["code"] == -32024
            stream.close()
            print("Mcp-Name enforcement and live access revocation passed")
        finally:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    run()
