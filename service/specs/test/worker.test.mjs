import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { pass, holder, sideBySide } from "../src/worker.js";
import { answer, pick, collect, deliver } from "../src/live.js";
import { COMMANDS } from "../src/commands.js";
import { database } from "./d1.mjs";

const ORIGIN = "https://specs.example";
const hex = bytes => Buffer.from(bytes).toString("hex");
const NICK = { id: "424242424242424242", username: "nick" };

// Stands in for the per-account relays: the same `answer` logic the real
// one uses, over computers that just record what they are sent.
function relays() {
  const accounts = new Map(), pending = new Map();
  return {
    // `card` makes the computer answer a comparison request, as rigcord does.
    connect(id, name, main = false, card = null) {
      const computer = { name, main, since: accounts.get(id)?.length ?? 0, sent: [], send(text) {
        const message = JSON.parse(text); this.sent.push(message);
        if (message.want && card) deliver(pending, JSON.stringify({ card: { id: message.want.id, ...card } }));
      } };
      accounts.set(id, [...(accounts.get(id) ?? []), computer]);
      return computer;
    },
    idFromName: id => id,
    get: id => ({ fetch: async (url, init) => new URL(url).pathname === "/collect"
      ? Response.json(await collect(accounts.get(id) ?? [], pending, 50))
      : Response.json(answer(accounts.get(id) ?? [], new URL(url).pathname, init?.body ? JSON.parse(init.body) : {})) }),
  };
}

async function setup() {
  const keys = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const env = {
    DB: database(), LIVE: relays(),
    DISCORD_CLIENT_ID: "123456789012345678", DISCORD_CLIENT_SECRET: "shh",
    DISCORD_PUBLIC_KEY: hex(await crypto.subtle.exportKey("raw", keys.publicKey)),
  };
  const background = [], ctx = { waitUntil: promise => background.push(promise) };
  const get = (path, headers = {}) => worker.fetch(new Request(ORIGIN + path, { headers, redirect: "manual" }), env, ctx);
  const interact = async (payload, key = keys.privateKey) => {
    const body = JSON.stringify(payload), timestamp = "1700000000";
    const signature = hex(await crypto.subtle.sign("Ed25519", key, new TextEncoder().encode(timestamp + body)));
    return worker.fetch(new Request(ORIGIN + "/interactions", { method: "POST", body,
      headers: { "x-signature-ed25519": signature, "x-signature-timestamp": timestamp } }), env, ctx);
  };
  const press = (user, custom_id) => interact({ type: 3, user, application_id: "123456789012345678", token: "button-token", data: { custom_id } });
  const command = (user, name, options = {}, type = 2) => interact({ type, user, application_id: "123456789012345678", token: "reply-token",
    data: { name, options: Object.entries(options).map(([name, value]) => ({ name, value })) } });
  return { env, get, interact, command, press, background, keys };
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

const NOVA = { id: "515151515151515151", username: "nova" };
const CARD = { title: "Desktop", fields: [{ name: "Processor", value: "i5-13600K" }, { name: "Drives", value: "`/`  1 / 2\n`/mnt/games`  2 / 4" }] };

test("comparing asks the other person first, and only their yes posts both computers", async () => {
  const { env, command, press, background } = await setup();
  const mine = env.LIVE.connect(NICK.id, "Desktop", true, CARD);
  const theirs = env.LIVE.connect(NOVA.id, "Laptop", false, { title: "Laptop", fields: [{ name: "Processor", value: "Ryzen 7" }, { name: "Battery", value: "80%" }] });

  const asked = await (await command(NICK, "specs-compare", { with: NOVA.id })).json();
  assert.equal(asked.type, 4);
  assert.deepEqual(asked.data.allowed_mentions, { users: [NOVA.id] });
  const [yes, no] = asked.data.components[0].components.map(button => button.custom_id);
  // Asking read nothing from either computer.
  assert.deepEqual([mine.sent, theirs.sent], [[], []]);

  // The asker, or anyone else, cannot answer for the person asked.
  const refused = await (await press(NICK, yes)).json();
  assert.equal(refused.data.flags, 64);
  assert.match(refused.data.content, /Only <@515151515151515151> can answer/);
  assert.deepEqual([mine.sent, theirs.sent], [[], []]);

  // A no ends it without reading anything.
  const declined = await (await press(NOVA, no)).json();
  assert.equal(declined.type, 7);
  assert.match(declined.data.content, /declined/);
  assert.deepEqual(declined.data.components, []);
  assert.deepEqual([mine.sent, theirs.sent], [[], []]);

  // A yes collects both cards and puts them into the message that asked.
  let patched;
  globalThis.fetch = async (url, init) => { patched = { url: String(url), body: JSON.parse(init.body) }; return Response.json({}); };
  const accepted = await (await press(NOVA, yes)).json();
  assert.equal(accepted.type, 7);
  await Promise.all(background);
  assert.match(patched.url, /\/webhooks\/123456789012345678\/button-token\/messages\/@original$/);
  const embed = patched.body.embeds[0];
  assert.equal(embed.title, "Desktop and Laptop");
  assert.deepEqual(embed.fields, [
    { name: "Processor", value: "<@424242424242424242>: i5-13600K\n<@515151515151515151>: Ryzen 7" },
    { name: "Drives", value: "<@424242424242424242>:\n`/`  1 / 2\n`/mnt/games`  2 / 4\n<@515151515151515151>: not shown" },
    { name: "Battery", value: "<@424242424242424242>: not shown\n<@515151515151515151>: 80%" },
  ]);
  assert.deepEqual(patched.body.allowed_mentions, { parse: [] });
});

test("comparing says plainly when it cannot happen", async () => {
  const { env, command, press, background } = await setup();
  const content = async (...args) => (await (await command(...args)).json()).data.content;
  assert.match(await content(NICK, "specs-compare", { with: NICK.id }), /other than yourself/);
  assert.match(await content(NICK, "specs-compare", { with: NOVA.id }), /not running on any computer linked to your account/);
  env.LIVE.connect(NICK.id, "Desktop", true, CARD);
  assert.match(await content(NICK, "specs-compare", { with: NOVA.id }), /<@515151515151515151> does not have rigcord running/);

  // An older rigcord that does not answer the request is named, not hidden.
  env.LIVE.connect(NOVA.id, "Laptop");
  let patched;
  globalThis.fetch = async (url, init) => { patched = JSON.parse(init.body); return Response.json({}); };
  await press(NOVA, `cmp:yes:${NICK.id}:${NOVA.id}`);
  await Promise.all(background);
  assert.match(patched.content, /rigcord of <@515151515151515151> did not answer/);
  assert.equal(patched.embeds, undefined);
  assert.match((await (await press(NOVA, "cmp:yes:1:2")).json()).data.content, /not one of mine/);
});

test("a comparison ends with a verdict on what both computers show", () => {
  const card = rows => ({ title: "Desktop", fields: Object.entries(rows).map(([name, value]) => ({ name, value })) });
  const verdict = (a, b) => sideBySide("1", card(a), "2", card(b)).fields.find(f => f.name === "Verdict")?.value;
  const big = { Memory: "8.9 GiB / 62.5 GiB · swap 0.0 GiB / 62.5 GiB", Storage: "1.20 TiB / 2.00 TiB", Uptime: "43d 2h", Installed: "412 days ago" };
  const small = { Memory: "8.9 GiB / 31.2 GiB", Storage: "100.0 GiB / 931.0 GiB", Uptime: "12m", Installed: "1 day ago" };
  const swept = ["More memory: <@2>, 62.5 GiB to 31.2 GiB.", "More storage: <@2>, 2.00 TiB to 931.0 GiB.",
    "Longest without a reboot: <@2>, 43d 2h to 12m. Please reboot.",
    "Longest without reinstalling: <@2>, 412 days to 1 day. The other one just moved in.", "A clean sweep for <@2>."];
  assert.equal(verdict(small, big), swept.join("\n"));

  // Nearly the same is a tie; a row only one of them shows is not judged.
  assert.equal(verdict({ Memory: "1.0 GiB / 31.2 GiB", Uptime: "4h 12m" }, { Memory: "2.0 GiB / 31.1 GiB" }), "More memory: a tie");
  assert.equal(verdict({ Memory: "plenty" }, { Memory: "/ 99999999 GiB" }), undefined);
  assert.equal(verdict({ Uptime: "@everyone 3d" }, { Uptime: "1h 1m" }), undefined);
});

test("a comparison card survives odd input from a computer", () => {
  const embed = sideBySide("1", { title: 7, fields: "no" }, "2", { fields: [{ name: "x".repeat(99), value: "y".repeat(2000) }, { name: "", value: "z" }, null] });
  assert.equal(embed.title, "Computer and Computer");
  assert.equal(embed.fields.length, 1);
  assert.ok(embed.fields[0].name.length <= 40 && embed.fields[0].value.length <= 1024);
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
  assert.match(await (await get("/")).text(), /Registered just now: \/specs, \/specs-private, \/specs-compare/);
  assert.match(await (await get("/")).text(), /commands are registered/);
  assert.equal(puts, 1);
  assert.ok(COMMANDS.filter(c => c.name !== "specs-compare").every(c => c.options[0].autocomplete));
  const privacy = await get("/privacy");
  assert.equal(privacy.status, 200);
  assert.match(await privacy.text(), /Nothing about any person or computer/);
});
