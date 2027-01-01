// What the worker does, without anything of Cloudflare in it.

const REPO = "NoxLoveYa/lampkey";
const API = "https://api.github.com";
const LONGEST_BODY = 16 * 1024;
export const A_DAY_EACH = 5;
export const A_DAY_ALL = 100;

// The fields of a report and the most characters of each. The app cuts the words at the same length
// (crates/gui/src/update/report.rs).
const FIELDS = { words: 4000, keyboard: 120, version: 20, system: 80 };
const KINDS = ["Light", "Keys", "Crash", "Slow", "Other"];
const VERSION = /^\d{1,6}\.\d{1,6}\.\d{1,6}$/;

const answer = (status, text) => new Response(text, { status });

// 201 posted. 400, 413 never will be. 429 and 502: try again later.
export async function handle(request, env, { fetch, now }) {
  if (new URL(request.url).pathname !== "/report") return answer(404, "not here");
  if (request.method !== "POST") return answer(405, "POST only");
  const text = await readUpTo(request, LONGEST_BODY);
  if (text === null) return answer(413, "too long");
  const report = check(text);
  if (!report) return answer(400, "not a report");

  // Not the address itself: what is kept is good for a day and says nothing about anyone.
  const sender = await sha256(`${new Date(now()).toISOString().slice(0, 10)} ${request.headers.get("cf-connecting-ip")}`);
  const counter = env.COUNTER.get(env.COUNTER.idFromName("all"));
  if (!(await counter.take(sender))) return answer(429, "too many today");
  try {
    await post(issue(report), env, { fetch, now });
    return answer(201, "posted");
  } catch (error) {
    console.error(String(error));
    return answer(502, "GitHub did not take it");
  }
}

// Whether `sender` may post one more today, and what to remember then.
export function take(state, sender, now) {
  const day = Math.floor(now / 86_400_000);
  const today = state?.day === day ? state : { day, all: 0, each: {} };
  const mine = today.each[sender] ?? 0;
  if (mine >= A_DAY_EACH || today.all >= A_DAY_ALL) return { ok: false, state: today };
  return { ok: true, state: { day, all: today.all + 1, each: { ...today.each, [sender]: mine + 1 } } };
}

async function readUpTo(request, limit) {
  const chunks = [];
  let length = 0;
  for await (const chunk of request.body ?? []) {
    length += chunk.length;
    if (length > limit) return null;
    chunks.push(chunk);
  }
  return new TextDecoder().decode(await new Blob(chunks).arrayBuffer());
}

export function check(text) {
  let given;
  try {
    given = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof given !== "object" || given === null || !KINDS.includes(given.kind)) return null;
  const report = { kind: given.kind };
  for (const [field, most] of Object.entries(FIELDS)) {
    if (typeof given[field] !== "string") return null;
    // No control characters, and none that turn the direction of the text; line ends stay in the words only.
    const clean = given[field]
      .replace(/\r\n?/g, "\n")
      .replace(/[\u0000-\u0009\u000b-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, " ")
      .replace(/\n/g, field === "words" ? "\n" : " ")
      .trim();
    if (!clean || clean.length > most) return null;
    report[field] = clean;
  }
  if (!VERSION.test(report.version)) return null;
  if (given.back_to != null) {
    if (typeof given.back_to !== "string" || !VERSION.test(given.back_to)) return null;
    report.back_to = given.back_to;
  }
  return report;
}

// In a block of code nothing is a link, a picture or a mention. Its fence is longer than any in the text.
function asIs(given) {
  // Such a block does not wrap by itself.
  const text = given.replace(/(.{1,100})(?: +|(?<=.{100})(?=.))/g, (run, line) => (line.length > 80 ? `${line}\n` : run));
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((run) => run.length));
  const fence = "`".repeat(longest + 1);
  return `${fence}text\n${text}\n${fence}`;
}

export function issue(report) {
  const first = [...report.words.split("\n")[0]];
  const short = first.slice(0, 60).join("") + (first.length > 60 ? "…" : "");
  const facts = [
    `Keyboard: ${report.keyboard}`,
    `Lampkey:  ${report.version}${report.back_to ? `, went back to ${report.back_to}` : ""}`,
    `Windows:  ${report.system}`,
  ];
  return {
    // A title is no Markdown, but a mention in it would still call someone.
    title: `${report.kind}: ${short.replace(/@/g, "@\u200b")}`,
    body: `${asIs(report.words)}\n\n${asIs(facts.join("\n"))}\n\nSent from the app, without an account: the sender can't be asked.`,
    labels: ["bug"],
  };
}

async function post(issue, env, { fetch, now }) {
  const call = async (path, token, body) => {
    const response = await fetch(`${API}${path}`, {
      method: "POST",
      headers: {
        authorization: `Bearer ${token}`,
        accept: "application/vnd.github+json",
        "user-agent": "lampkey-reports",
        "content-type": "application/json",
      },
      body: JSON.stringify(body),
    });
    if (response.status !== 201) throw new Error(`${path}: ${response.status}`);
    return response.json();
  };
  const jwt = await appToken(env.GITHUB_APP_ID, env.GITHUB_APP_KEY, now());
  const rights = { permissions: { issues: "write" }, repositories: [REPO.split("/")[1]] };
  const { token } = await call(`/app/installations/${env.GITHUB_INSTALLATION_ID}/access_tokens`, jwt, rights);
  await call(`/repos/${REPO}/issues`, token, issue);
}

// How a GitHub App says who it is: ten minutes at most, begun a minute ago for a clock that is wrong.
export async function appToken(id, pem, now) {
  const seconds = Math.floor(now / 1000);
  const part = (value) => base64url(new TextEncoder().encode(JSON.stringify(value)));
  const claim = `${part({ alg: "RS256", typ: "JWT" })}.${part({ iat: seconds - 60, exp: seconds + 480, iss: String(id) })}`;
  const algorithm = { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" };
  const key = await crypto.subtle.importKey("pkcs8", pkcs8(pem), algorithm, false, ["sign"]);
  const signature = await crypto.subtle.sign(algorithm, key, new TextEncoder().encode(claim));
  return `${claim}.${base64url(new Uint8Array(signature))}`;
}

// GitHub gives the key as PKCS#1 ("BEGIN RSA PRIVATE KEY"), and Web Crypto takes only PKCS#8, which has it inside.
function pkcs8(pem) {
  const der = Uint8Array.from(atob(pem.replace(/-----[^-]+-----|\s/g, "")), (c) => c.charCodeAt(0));
  if (!pem.includes("RSA PRIVATE KEY")) return der;
  const node = (tag, ...parts) => {
    const content = parts.flatMap((p) => [...p]);
    const n = content.length;
    const length = n < 128 ? [n] : n < 256 ? [0x81, n] : [0x82, n >> 8, n & 255];
    return [tag, ...length, ...content];
  };
  const rsa = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00];
  return new Uint8Array(node(0x30, [0x02, 0x01, 0x00], node(0x30, rsa), node(0x04, der)));
}

const base64url = (bytes) =>
  btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

const sha256 = async (text) =>
  base64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
