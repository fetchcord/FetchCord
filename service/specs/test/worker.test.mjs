import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { pass, holder } from "../src/worker.js";
import { answer, pick } from "../src/live.js";
import { COMMANDS } from "../src/commands.js";
import { database } from "./d1.mjs";

const ORIGIN = "https://specs.example";
const hex = bytes => Buffer.from(bytes).toString("hex");
const NICK = { id: "424242424242424242", username: "nick" };

// Stands in for the per-account relays: the same `answer` logic the real
// one uses, over computers that just record what they are sent.
function relays() {
  const accounts = new Map();
  return {
    connect(id, name, main = false) {
      const computer = { name, main, since: accounts.get(id)?.length ?? 0, sent: [], send(text) { this.sent.push(JSON.parse(text)); } };
      accounts.set(id, [...(accounts.get(id) ?? []), computer]);
      return computer;
    },
    idFromName: id => id,
    get: id => ({ fetch: async (url, init) => Response.json(answer(accounts.get(id) ?? [], new URL(url).pathname, init?.body ? JSON.parse(init.body) : {})) }),
  };
}

async function setup() {
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const env = {
    DB: database(), LIVE: relays(),
    DISCORD_CLIENT_ID: "123456789012345678", DISCORD_CLIENT_SECRET: "shh",
    DISCORD_PUBLIC_KEY: hex(await crypto.subtle.exportKey("raw", keys.publicKey)),
  };
  const get = (path, headers = {}) => worker.fetch(new Request(ORIGIN + path, { headers, redirect: "manual" }), env);
  const interact = async (payload, key = keys.privateKey) => {
    const body = JSON.stringify(payload), timestamp = "1700000000";
    const signature = hex(await crypto.subtle.sign("Ed25519", key, new TextEncoder().encode(timestamp + body)));
    return worker.fetch(new Request(ORIGIN + "/interactions", { method: "POST", body,
      headers: { "x-signature-ed25519": signature, "x-signature-timestamp": timestamp } }), env);
  };
  const command = (user, name, options = {}, type = 2) => interact({ type, user, application_id: "123456789012345678", token: "reply-token",
    data: { name, options: Object.entries(options).map(([name, value]) => ({ name, value })) } });
  return { env, get, interact, command, keys };
}

test("/specs is passed to the default computer, which gets the reply token", async () => {
  const { env, command } = await setup();
  const laptop = env.LIVE.connect(NICK.id, "Laptop"), desktop = env.LIVE.connect(NICK.id, "Desktop", true);
  env.LIVE.connect(NICK.id, "Server");

  const reply = await (await command(NICK, "specs")).json();
  assert.deepEqual(reply, { type: 5, data: { flags: 0 } });
  assert.deepEqual(desktop.sent, [{ ask: { application: "123456789012345678", token: "reply-token" } }]);
  assert.deepEqual(laptop.sent, []);

  // Private is its own command, and a named computer overrides the default.
  assert.equal((await (await command(NICK, "specs-private", { computer: "laptop" })).json()).data.flags, 64);
  assert.equal(laptop.sent.length, 1);
  assert.match((await (await command(NICK, "specs", { computer: "nas" })).json()).data.content, /Running now: Laptop, Desktop, Server/);
});

test("with no rigcord running, /specs says so and nothing is stored", async () => {
  const { env, command } = await setup();
  const reply = await (await command(NICK, "specs")).json();
  assert.equal(reply.data.flags, 64);
  assert.match(reply.data.content, /not running on any computer/);
  // The database has one table, and it is about commands, not people.
  const tables = env.DB.raw.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all().map(t => t.name);
  assert.deepEqual(tables, ["meta"]);
  assert.deepEqual(env.DB.raw.prepare("SELECT * FROM meta").all(), []);
});

test("the computer option fills itself in from what is running", async () => {
  const { env, command } = await setup();
  env.LIVE.connect(NICK.id, "Desktop"); env.LIVE.connect(NICK.id, "Laptop"); env.LIVE.connect("999999999999999999", "Someone else's");
  const all = await (await command(NICK, "specs", { computer: "" }, 4)).json();
  assert.deepEqual(all, { type: 8, data: { choices: [{ name: "Desktop", value: "Desktop" }, { name: "Laptop", value: "Laptop" }] } });
  const some = await (await command(NICK, "specs", { computer: "lap" }, 4)).json();
  assert.deepEqual(some.data.choices.map(c => c.name), ["Laptop"]);
});

test("which computer answers", () => {
  const c = (name, main, since) => ({ name, main, since });
  assert.equal(pick([c("a", false, 1), c("b", false, 2)], "").name, "b");
  assert.equal(pick([c("a", true, 1), c("b", false, 2)], "").name, "a");
  assert.equal(pick([c("a", true, 1), c("b", true, 2)], "").name, "b");
  assert.equal(pick([c("a", true, 1)], "A").name, "a");
  assert.equal(pick([c("a", true, 1)], "z"), null);
  assert.equal(pick([], ""), null);
});

test("requests that Discord did not sign are refused", async () => {
  const { command, interact, env } = await setup();
  const other = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  assert.equal((await interact({ type: 1 }, other.privateKey)).status, 401);
  const unsigned = await worker.fetch(new Request(ORIGIN + "/interactions", { method: "POST", body: '{"type":1}' }), env);
  assert.equal(unsigned.status, 401);
  assert.deepEqual(await (await interact({ type: 1 })).json(), { type: 1 });
  assert.match((await (await command(NICK, "something-else")).json()).data.content, /Unknown command/);
});

test("signing in sends a pass back to rigcord on that computer, and only there", async () => {
  const { env, get } = await setup();
  globalThis.fetch = async (url, init) => {
    if (String(url).endsWith("/oauth2/token")) {
      assert.equal(init.body.get("redirect_uri"), ORIGIN + "/callback");
      return Response.json({ access_token: "access" });
    }
    assert.equal(init.headers.authorization, "Bearer access");
    return Response.json(NICK);
  };
  const word = "ab".repeat(16);
  const done = await get(`/callback?code=c&state=47123.${word}`);
  assert.equal(done.status, 302);
  const back = new URL(done.headers.get("location"));
  assert.equal(back.origin, "http://127.0.0.1:47123");
  assert.equal(back.pathname, "/api/share/done");
  assert.equal(back.searchParams.get("word"), word);
  assert.equal(await holder(env, back.searchParams.get("pass")), NICK.id);

  // A state that is not a port and a word goes nowhere.
  for (const state of ["evil.example", `80.${word}`, `99999.${word}`, "47123.short", `47123.${word}@evil.example`]) {
    assert.equal((await get(`/callback?code=c&state=${encodeURIComponent(state)}`)).status, 400, state);
  }
  globalThis.fetch = async () => new Response("no", { status: 400 });
  assert.equal((await get(`/callback?code=c&state=47123.${word}`)).status, 400);
});

test("an approval given inside the Discord app is traded for a pass", async () => {
  const { env } = await setup();
  const post = body => worker.fetch(new Request(ORIGIN + "/v1/link", { method: "POST", body }), env);
  globalThis.fetch = async (url, init) => {
    if (String(url).endsWith("/oauth2/token")) {
      assert.equal(init.body.get("redirect_uri"), null);
      return init.body.get("code") === "goodcode12345" ? Response.json({ access_token: "access" }) : new Response("no", { status: 400 });
    }
    return Response.json(NICK);
  };
  const linked = await (await post(JSON.stringify({ code: "goodcode12345" }))).json();
  assert.equal(await holder(env, linked.pass), NICK.id);
  assert.equal((await post(JSON.stringify({ code: "wrongcode12345" }))).status, 400);
  assert.equal((await post(JSON.stringify({ code: "../../x" }))).status, 400);
  assert.equal((await post("not json")).status, 400);
});

test("only a pass this service signed opens a connection", async () => {
  const { env, get } = await setup();
  const good = await pass(env, NICK.id);
  assert.equal(await holder(env, good), NICK.id);
  // Someone else's ID with this signature, a made-up signature, or another service's pass.
  assert.equal(await holder(env, good.replace(NICK.id, "111111111111111111")), null);
  assert.equal(await holder(env, `${NICK.id}.${"0".repeat(64)}`), null);
  assert.equal(await holder({ ...env, DISCORD_CLIENT_SECRET: "other" }, good), null);
  assert.equal(await holder(env, ""), null);

  assert.equal((await get("/v1/live?name=Desktop")).status, 401);
  assert.equal((await get("/v1/live?name=Desktop", { authorization: `Bearer ${NICK.id}.${"0".repeat(64)}` })).status, 401);
  assert.equal((await get("/v1/live?name=Desktop", { authorization: `Bearer ${good}` })).status, 426);
  assert.deepEqual(await (await get("/v1/about")).json(), { client_id: "123456789012345678" });
});

test("the home page registers the commands once", async () => {
  const { get } = await setup();
  let puts = 0;
  globalThis.fetch = async (url, init) => {
    if (String(url).endsWith("/oauth2/token")) return Response.json({ access_token: "app" });
    assert.match(String(url), /\/applications\/123456789012345678\/commands$/);
    puts += 1;
    return Response.json(JSON.parse(init.body));
  };
  assert.match(await (await get("/")).text(), /Registered just now: \/specs, \/specs-private/);
  assert.match(await (await get("/")).text(), /commands are registered/);
  assert.equal(puts, 1);
  assert.ok(COMMANDS.every(c => c.options[0].autocomplete));
  const privacy = await get("/privacy");
  assert.equal(privacy.status, 200);
  assert.match(await privacy.text(), /Nothing about any person or computer/);
});
