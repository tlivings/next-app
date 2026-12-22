// One sandbox alert. Read the device token from stdin, never from argv.
import { createPrivateKey, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { connect } from "node:http2";
import { pathToFileURL } from "node:url";

const encode = value => Buffer.from(JSON.stringify(value)).toString("base64url");

export function probeHeaders(team, keyId, topic, device, key, now) {
  if (![team, keyId].every(id => typeof id === "string" && /^[A-Z0-9]{10}$/.test(id))
      || !topic || !/^[A-Za-z0-9.-]+$/.test(topic) || !/^(?:[a-f0-9]{2})+$/i.test(device)) {
    throw new Error("Check team, key ID, bundle ID and hexadecimal device token");
  }
  if (key.asymmetricKeyDetails?.namedCurve !== "prime256v1") {
    throw new Error("Expected an Apple P-256 signing key");
  }
  const header = encode({ alg: "ES256", kid: keyId });
  const claims = encode({ iss: team, iat: Math.floor(now / 1000) });
  const input = header + "." + claims;
  const signature = sign("sha256", Buffer.from(input), {
    key, dsaEncoding: "ieee-p1363",
  }).toString("base64url");
  return {
    ":method": "POST",
    ":path": "/3/device/" + device,
    authorization: "bearer " + input + "." + signature,
    "apns-topic": topic,
    "apns-push-type": "alert",
    "apns-expiration": "0",
  };
}

export async function send(headers, open = connect, alert = "Next push test") {
  const session = open("https://api.sandbox.push.apple.com");
  session.setTimeout(15000, () => session.destroy(new Error("APNs timeout")));
  try {
    await new Promise((resolve, reject) => {
      session.once("error", reject);
      const request = session.request(headers);
      let status, body = "";
      request.once("error", reject);
      request.on("response", response => { status = response[":status"]; });
      request.setEncoding("utf8");
      request.on("data", chunk => { body += chunk; });
      request.on("end", () => {
        if (status === 200) return resolve();
        let reason;
        try { reason = JSON.parse(body).reason; } catch { /* Non-JSON rejection */ }
        reject(new Error("APNs " + status + " " + (reason ?? "unknown response")));
      });
      request.end(JSON.stringify({ aps: { alert, sound: "default" } }));
    });
  } finally {
    session.destroy();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const [, , team, keyId, topic, path, alert] = process.argv;
    if (!path || process.stdin.isTTY) throw new Error("Pipe device token to node apns-probe.mjs TEAM KEY_ID BUNDLE_ID KEY_PATH");
    const key = createPrivateKey(readFileSync(path));
    await send(probeHeaders(team, keyId, topic, readFileSync(0, "utf8").trim(), key, Date.now()), connect, alert);
    console.log("APNs accepted the alert. Check the locked phone for delivery.");
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
