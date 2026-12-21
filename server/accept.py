"""Redeem a Next invitation from stdin. Keep the resulting file private."""
import json
import os
from pathlib import Path
import sys
from http.client import HTTPConnection, HTTPSConnection
from urllib.parse import urlsplit


def claim(ticket):
    url = urlsplit(ticket["claim"])
    if url.path != "/agents/claim" or url.username or url.query or url.fragment:
        raise ValueError("Invalid invitation URL")
    if url.scheme == "https":
        client = HTTPSConnection(url.hostname, url.port, timeout=10)
    elif url.scheme == "http" and url.hostname == "127.0.0.1":
        client = HTTPConnection(url.hostname, url.port, timeout=10)
    else:
        raise ValueError("Use HTTPS or a local tunnel")
    if ticket["mcp"] != url._replace(path="/agents/mcp").geturl():
        raise ValueError("Endpoint mismatch")
    try:
        client.request("POST", url.path, headers={"Authorization": "Bearer " + ticket["secret"]})
        reply = client.getresponse()
        if reply.status != 200:
            raise RuntimeError("Invitation unavailable. Ask the owner for a new one.")
        return json.load(reply)
    finally:
        client.close()


if __name__ == "__main__":
    os.umask(0o077)
    if len(sys.argv) != 2:
        sys.exit("Pass a new private file path and pipe the invitation into stdin.")
    ticket = json.loads(sys.stdin.read().rpartition("\nOne-time invitation\n")[2])
    path = Path(sys.argv[1]).expanduser()
    with path.open("x") as f:
        try:
            result = claim(ticket)
        except Exception:
            path.unlink()
            raise
        json.dump({"url": ticket["mcp"], "token": result["token"]}, f)
    print("Give only this code to the owner for approval:", result["code"])
