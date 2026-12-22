import assert from "node:assert/strict";
import { generateKeyPairSync, verify } from "node:crypto";
import { EventEmitter } from "node:events";
import test from "node:test";
import { probeHeaders, send } from "./apns-probe.mjs";

const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
const headers = device => probeHeaders("TEAM123456", "KEY1234567", "com.example.next", device, privateKey, 1234567);

test("sandbox probe signs a fresh provider token and rejects malformed device input", () => {
  assert.throws(() => headers("01/ab"), /hexadecimal/);
  const request = headers("01ab");
  assert.equal(request[":path"], "/3/device/01ab");
  assert.equal(request["apns-topic"], "com.example.next");
  assert.equal(request["apns-push-type"], "alert");
  assert.equal(request["apns-expiration"], "0");
  const [header, claims, signature] = request.authorization.slice(7).split(".");
  assert.deepEqual(JSON.parse(Buffer.from(header, "base64url")), { alg: "ES256", kid: "KEY1234567" });
  assert.deepEqual(JSON.parse(Buffer.from(claims, "base64url")), { iss: "TEAM123456", iat: 1234 });
  assert.ok(verify("sha256", Buffer.from(header + "." + claims),
    { key: publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(signature, "base64url")));
});

test("one generic alert per invocation, with explicit rejection", async () => {
  const open = status => url => {
    assert.equal(url, "https://api.sandbox.push.apple.com");
    return Object.assign(new EventEmitter(), {
      setTimeout() {}, destroy() {},
      request() {
        return Object.assign(new EventEmitter(), {
          setEncoding() {},
          end(body) {
            assert.deepEqual(JSON.parse(body), { aps: { alert: "Next push test", sound: "default" } });
            this.emit("response", { ":status": status });
            if (status !== 200) this.emit("data", '{"reason":"BadDeviceToken"}');
            this.emit("end");
          },
        });
      },
    });
  };
  await send(headers("1234"), open(200));
  await assert.rejects(send(headers("1234"), open(400)), /400 BadDeviceToken/);
});
