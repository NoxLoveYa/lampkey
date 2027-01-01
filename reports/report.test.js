import assert from "node:assert/strict";
import { createVerify, generateKeyPairSync } from "node:crypto";
import { test } from "node:test";

import { A_DAY_ALL, A_DAY_EACH, appToken, check, handle, issue, take } from "./report.js";

const NOW = Date.UTC(2027, 0, 5, 12);
const keys = generateKeyPairSync("rsa", { modulusLength: 2048 });
const pem = (type) => keys.privateKey.export({ type, format: "pem" });
const good = { kind: "Light", words: "It stops.\nAfter sleep.", keyboard: "Wooting 60HE, ANSI", version: "1.4.0", back_to: "1.3.0", system: "Windows 11 (26100)" };

function world(github = () => 201) {
  const calls = [];
  let state;
  const env = {
    GITHUB_APP_ID: "12", GITHUB_INSTALLATION_ID: "34", GITHUB_APP_KEY: pem("pkcs1"),
    COUNTER: { idFromName: (n) => n, get: () => ({ take: async (who) => { const t = take(state, who, NOW); if (t.ok) state = t.state; return t.ok; } }) },
  };
  const fetch = async (url, init) => {
    calls.push({ url, ...init, body: JSON.parse(init.body) });
    return Response.json({ token: "ghs_x" }, { status: github(url) });
  };
  const send = (body, { ip = "1.2.3.4", method = "POST", path = "/report" } = {}) =>
    handle(new Request(`https://reports.example${path}`, { method, headers: { "cf-connecting-ip": ip }, body: method === "GET" ? undefined : typeof body === "string" ? body : JSON.stringify(body) }), env, { fetch, now: () => NOW });
  return { calls, send, state: () => state };
}

test("a report becomes an issue with the label", async () => {
  const w = world();
  assert.equal((await w.send(good)).status, 201);
  assert.deepEqual(w.calls.map((c) => c.url), [
    "https://api.github.com/app/installations/34/access_tokens",
    "https://api.github.com/repos/NoxLoveYa/lampkey/issues",
  ]);
  assert.deepEqual(w.calls[0].body, { permissions: { issues: "write" }, repositories: ["lampkey"] });
  assert.equal(w.calls[1].headers.authorization, "Bearer ghs_x");
  const { title, body, labels } = w.calls[1].body;
  assert.equal(title, "Light: It stops.");
  assert.deepEqual(labels, ["bug"]);
  assert.match(body, /It stops\.\nAfter sleep\.[^]*Wooting 60HE, ANSI[^]*1\.4\.0, went back to 1\.3\.0[^]*Windows 11/);
  assert.ok(!JSON.stringify(w.state()).includes("1.2.3.4"), "the address is not kept");
});

test("both forms of the key sign as the app", async () => {
  for (const type of ["pkcs1", "pkcs8"]) {
    const [head, claims, signature] = (await appToken(12, pem(type), NOW)).split(".");
    assert.ok(createVerify("RSA-SHA256").update(`${head}.${claims}`).verify(keys.publicKey, signature, "base64url"), type);
    const { iat, exp, iss } = JSON.parse(Buffer.from(claims, "base64url"));
    assert.ok(iss === "12" && exp - iat <= 600 && iat < NOW / 1000);
  }
});

test("what is no report is refused and reaches nobody", async () => {
  const w = world();
  const bad = ["", "[]", "null", "{", { ...good, kind: "Spam" }, { ...good, words: " " }, { ...good, words: "x".repeat(4001) },
    { ...good, words: 1 }, { ...good, version: "1.4" }, { ...good, back_to: "[x](http://y)" }, { ...good, keyboard: undefined }];
  for (const body of bad) assert.equal((await w.send(body)).status, 400, JSON.stringify(body));
  assert.equal((await w.send("x".repeat(17_000))).status, 413);
  assert.equal((await w.send(null, { method: "GET" })).status, 405);
  assert.equal((await w.send(good, { path: "/" })).status, 404);
  assert.equal(w.calls.length, 0);
  assert.equal(w.state(), undefined, "and costs nobody a report");
});

test("words stay words", () => {
  const words = "@NoxLoveYa ![x](http://evil/x.png)\n````\n# big <img src=x> #1\u202e";
  const { title, body } = issue(check(JSON.stringify({ ...good, words, keyboard: "a\n```\n@b" })));
  assert.ok(!title.includes("@NoxLoveYa"));
  assert.ok(body.startsWith("`````text\n") && body.includes("\n`````\n\n````text\nKeyboard: a ``` @b"));
  assert.ok(!body.includes("\u202e"));
});

test("a sender and a day have a limit, and the next day is new", async () => {
  const w = world();
  for (let i = 0; i < A_DAY_EACH; i++) assert.equal((await w.send(good)).status, 201);
  assert.equal((await w.send(good)).status, 429);
  assert.equal((await w.send(good, { ip: "5.6.7.8" })).status, 201, "another one still may");
  let state;
  for (let i = 0; i < A_DAY_ALL; i++) ({ state } = take(state, `s${i}`, NOW));
  assert.equal(take(state, "one more", NOW).ok, false);
  assert.equal(take(state, "one more", NOW + 86_400_000).ok, true);
});

test("GitHub down is told, so that the app tries again", async () => {
  assert.equal((await world(() => 503).send(good)).status, 502);
  assert.equal((await world((url) => (url.endsWith("/issues") ? 403 : 201)).send(good)).status, 502);
});
