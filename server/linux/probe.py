"""Health checks for a loopback Next MCP service."""
from http.client import HTTPConnection
import json


class Client:
    path = "/mcp"

    def __init__(self, port, token):
        self.port = port
        self.headers = {
            "Accept": "application/json, text/event-stream",
            "Content-Type": "application/json",
            "Authorization": "Bearer " + token,
        }
        self.number = 0

    def post(self, message, headers=None, expected=200):
        http = HTTPConnection("127.0.0.1", self.port, timeout=4)
        try:
            http.request("POST", self.path, json.dumps(message), self.headers if headers is None else headers)
            response = http.getresponse()
            body = response.read()
            if response.status != expected:
                raise RuntimeError(f"MCP HTTP {response.status}, expected {expected}")
            session = response.getheader("Mcp-Session-Id")
            if session:
                self.headers["Mcp-Session-Id"] = session
            if expected == 200:
                result = json.loads(body)
                if "error" in result or result["result"].get("isError"):
                    raise RuntimeError("MCP request rejected")
                return result["result"]
        finally:
            http.close()

    def request(self, method, params):
        self.number += 1
        return self.post(dict(jsonrpc="2.0", id=self.number, method=method, params=params))

    def start(self):
        params = dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="next-check", version="1"))
        msg = dict(jsonrpc="2.0", id=0, method="initialize", params=params)
        self.post(msg, {}, 401)
        self.post(msg, dict(self.headers, Authorization="Bearer invalid"), 401)
        self.post(msg, dict(self.headers, Host="untrusted.invalid"), 403)
        self.post(msg, dict(self.headers, Origin="https://untrusted.invalid"), 403)
        self.request("initialize", params)
        self.post(dict(jsonrpc="2.0", method="notifications/initialized"), expected=202)
        return self

    def call(self, name, **arguments):
        return self.request("tools/call", dict(name=name, arguments=arguments))["structuredContent"]
