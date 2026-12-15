import { test } from "node:test";
import assert from "node:assert/strict";
import worker, { pass, holder, sideBySide } from "../src/worker.js";
import { answer, pick, collect, deliver, awake, nextTurn, Live } from "../src/live.js";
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
    // `card` makes the computer answer a comparison request, as FetchCord does.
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

test("with no FetchCord running, /specs says so and nothing is stored", async () => {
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
  const list = { generic: { os: "icons/generic/os.png?v=1" }, categories: { os: [] } };
  globalThis.fetch = async (url, init) => {
    if (String(url) === "https://fetchcord.org/FetchCord/index.json") return Response.json(list);
    patched = { url: String(url), body: JSON.parse(init.body) };
    return Response.json({});
  };
  const accepted = await (await press(NOVA, yes)).json();
  assert.equal(accepted.type, 7);
  await Promise.all(background);
  assert.match(patched.url, /\/webhooks\/123456789012345678\/button-token\/messages\/@original$/);
  // The newer layout is refused unless the older parts are emptied.
  assert.deepEqual([patched.body.content, patched.body.embeds, patched.body.flags], [null, [], 32768]);
  const [desktop, , laptop] = patched.body.components[0].components;
  assert.equal(desktop.components[0].content, "### Desktop\n<@424242424242424242>\n**i5-13600K**");
  assert.equal(laptop.components[0].content, "### Laptop\n<@515151515151515151>\n**Ryzen 7**");
  assert.equal(laptop.accessory.media.url, "https://fetchcord.org/FetchCord/icons/generic/os.png?v=1");
  assert.deepEqual(patched.body.allowed_mentions, { parse: [] });
});

test("comparing says plainly when it cannot happen", async () => {
  const { env, command, press, background } = await setup();
  const content = async (...args) => (await (await command(...args)).json()).data.content;
  assert.match(await content(NICK, "specs-compare", { with: NICK.id }), /other than yourself/);
  assert.match(await content(NICK, "specs-compare", { with: NOVA.id }), /not running on any computer linked to your account/);
  env.LIVE.connect(NICK.id, "Desktop", true, CARD);
  assert.match(await content(NICK, "specs-compare", { with: NOVA.id }), /<@515151515151515151> does not have FetchCord running/);

  // An older FetchCord that does not answer the request is named, not hidden.
  env.LIVE.connect(NOVA.id, "Laptop");
  let patched;
  globalThis.fetch = async (url, init) => { patched = JSON.parse(init.body); return Response.json({}); };
  await press(NOVA, `cmp:yes:${NICK.id}:${NOVA.id}`);
  await Promise.all(background);
  assert.match(patched.content, /FetchCord of <@515151515151515151> did not answer/);
  assert.equal(patched.embeds, undefined);
  assert.match((await (await press(NOVA, "cmp:yes:1:2")).json()).data.content, /not one of mine/);
});

test("a comparison ends with a verdict on what both computers show", () => {
  const card = rows => ({ title: "Desktop", fields: Object.entries(rows).map(([name, value]) => ({ name, value })) });
  const verdict = (a, b) => sideBySide("1", card(a), "2", card(b))[0].components
    .map(part => part.content ?? "").find(text => text.startsWith("### Verdict\n"))?.slice(12);
  const big = { Memory: "8.9 GiB / 62.5 GiB · swap 0.0 GiB / 62.5 GiB", Storage: "1.20 TiB / 2.00 TiB", Uptime: "43d 2h", Installed: "412 days ago" };
  const small = { Memory: "8.9 GiB / 31.2 GiB", Storage: "100.0 GiB / 931.0 GiB", Uptime: "12m", Installed: "1 day ago" };
  assert.equal(verdict(small, big), ["🧠 Most memory: <@2>", "💾 Most storage: <@2>", "⏰ Longest without a reboot: <@2>",
    "🏠 Longest without reinstalling: <@2>", "🏆 A clean sweep for <@2>!", "-# 43 days without a reboot? Please reboot."].join("\n"));

  // Two 64 GB computers are a tie although one keeps some of it for itself;
  // a row only one of them shows is not judged.
  assert.equal(verdict({ Memory: "6.8 GiB / 62.5 GiB", Uptime: "4h 12m" }, { Memory: "55.8 GiB / 64.0 GiB" }), "🧠 Most memory: a tie");
  assert.equal(verdict({ Memory: "1.0 GiB / 31.2 GiB", Uptime: "1h 1m" }, { Memory: "2.0 GiB / 62.5 GiB", Uptime: "3h 1m" }),
    "🧠 Most memory: <@2>\n⏰ Longest without a reboot: <@2>");
  assert.equal(verdict({ Memory: "plenty" }, { Memory: "/ 99999999 GiB" }), undefined);
  assert.equal(verdict({ Uptime: "@everyone 3d" }, { Uptime: "1h 1m" }), undefined);
});

test("a comparison keeps to the hardware and finds the system's logo", () => {
  const fields = Object.entries({
    System: "macOS Golden Gate 27.0.1 (26A434) · Darwin 27.0.0",
    Computer: "MacBook Pro (16-inch, 2024, Three Thunderbolt 5 ports) · Laptop",
    Processor: "Apple M4 Max · 29% used",
    Graphics: "Apple M4 Max\nIntel Arc B580\nIntel UHD Graphics 770\nIntel Arc B580: 11% used · 2.3 GiB / 11.9 GiB · 52 °C",
    Memory: "55.8 GiB / 64.0 GiB · swap 8.0 GiB / 9.0 GiB",
    Storage: "900.0 GiB / 1.81 TiB",
    Drives: "`/`  1 / 2", Displays: "MAG 272Q: 2560x1440 @ 240 Hz\n1x1\n2x2\n3x3", Desktop: "Aqua · Quartz Compositor",
    Battery: "80%", Uptime: "33d 1h", Installed: "542 days ago",
  }).map(([name, value]) => ({ name, value }));
  const list = { generic: { os: "icons/generic/os.png" }, categories: { os: [
    { match: ["\\bmacos\\b"], icon: "icons/os/apple.png" }, { match: ["("], icon: "icons/os/broken.png" },
    { match: ["\\bmacos golden gate\\b"], icon: "icons/os/golden-gate.png?v=1" }, { match: ["\\bmacos golden gate 27\\b"] } ] } };
  const [part, , other] = sideBySide("1", { title: "Laptop", fields }, "2", {}, list)[0].components;
  assert.equal(part.components[0].content, ["### Laptop", "<@1> · macOS Golden Gate 27.0.1 · Aqua", "**Apple M4 Max**",
    "Intel Arc B580, Intel UHD Graphics 770", "64.0 GiB memory, 1.81 TiB storage", "2560x1440 @ 240 Hz, 1x1, 2 more",
    "MacBook Pro (16-inch, 2024)", "-# Up 33d 1h · Installed 542 days ago"].join("\n"));
  assert.equal(part.accessory.media.url, "https://fetchcord.org/FetchCord/icons/os/golden-gate.png?v=1");
  assert.equal(other.accessory.media.url, "https://fetchcord.org/FetchCord/icons/generic/os.png");
});

test("a comparison survives odd input from a computer", () => {
  const rows = ["System", "Computer", "Processor", "Graphics", "Memory", "Storage", "Displays", "Desktop", "Uptime", "Installed"];
  const long = rows.map(name => ({ name, value: "# " + "y".repeat(2000) }));
  const [empty, , full] = sideBySide("1", { title: 7, fields: "no" }, "2", { fields: [...long, { name: "", value: "z" }, null] })[0].components;
  // No icon list: the same text, without a logo.
  assert.deepEqual(empty, { type: 10, content: "### Computer\n<@1>" });
  assert.ok(full.content.length < 1900);   // Discord allows 4000 for both together
  assert.equal(full.content.match(/^#/gm).length, 1);
});

test("a comparison asks the next computer when the first stays silent", async () => {
  const pending = new Map(), asked = [];
  const computer = (name, since, reply, main = false) => ({ name, main, since, send(text) {
    asked.push(name);
    if (reply === "broken") throw new Error("closed");
    if (reply) deliver(pending, JSON.stringify({ card: { id: JSON.parse(text).want.id, title: name } }));
  } });
  const title = async (...list) => { asked.length = 0; return (await collect(list, pending, 20)).card?.title; };
  // The Mac connected last, but is asleep.
  assert.equal(await title(computer("Desktop", 1, true), computer("Mac", 2, false)), "Desktop");
  assert.deepEqual(asked, ["Mac", "Desktop"]);
  assert.equal(await title(computer("Desktop", 1, true), computer("Mac", 2, "broken")), "Desktop");
  // The default answers alone; the others are not bothered.
  assert.equal(await title(computer("Desktop", 1, true, true), computer("Mac", 2, true)), "Desktop");
  assert.deepEqual(asked, ["Desktop"]);
  assert.deepEqual(await collect([computer("a", 1, false), computer("b", 2, false)], pending, 5), { silent: true });
  assert.deepEqual(await collect([], pending, 5), { offline: true });
  assert.equal(pending.size, 0);
});

test("a computer that has gone quiet is not asked", async () => {
  assert.ok(awake(null, 1_000_000, 1_090_000), "just connected, no hello yet");
  assert.ok(awake(1_000_000, 5, 1_040_000));
  assert.ok(!awake(1_000_000, 5, 1_120_000));

  globalThis.WebSocketRequestResponsePair = class {};
  const now = Date.now(), socket = (name, since, heard) => ({ heard, deserializeAttachment: () => ({ name, main: false, since }) });
  const sockets = [socket("Desktop", now - 9e6, new Date(now - 20_000)), socket("Mac", now - 8e6, new Date(now - 7e6)), socket("New", now - 5, null)];
  const live = new Live({ setWebSocketAutoResponse() {}, getWebSockets: () => sockets, getWebSocketAutoResponseTimestamp: s => s.heard });
  assert.deepEqual((await (await live.fetch(new Request("https://live/names"))).json()).names, ["Desktop", "New"]);
  assert.equal(live.connections().length, 3);
});

// Computers on one account's relay, with sockets that record what they get.
function turns() {
  globalThis.WebSocketRequestResponsePair = class {};
  const sockets = [];
  const live = new Live({ setWebSocketAutoResponse() {}, getWebSockets: () => [...sockets], getWebSocketAutoResponseTimestamp: s => s.heard });
  const join = (name, since) => {
    const socket = { heard: new Date(), kept: { name, main: false, since }, got: [],
      serializeAttachment(value) { this.kept = structuredClone(value); }, deserializeAttachment() { return structuredClone(this.kept); },
      send(text) { this.got.push(JSON.parse(text).turn); }, close() {} };
    sockets.push(socket);
    return { socket, say: (state, only = false) => live.webSocketMessage(socket, JSON.stringify({ turn: { state, only } })),
      last: () => socket.got.at(-1), leave() { sockets.splice(sockets.indexOf(socket), 1); live.webSocketClose(socket, 1000); } };
  };
  return { join, live, showing: () => sockets.filter(s => s.kept.turn === "showing").map(s => s.kept.name) };
}

test("computers take turns with the presence", () => {
  const { join, showing } = turns();
  const now = Date.now(), pc = join("PC", now - 3), mac = join("Mac", now - 2), old = join("Old version", now - 1);
  pc.say("ready");
  assert.deepEqual(pc.last(), { yours: true, others: false });
  pc.say("done");
  assert.deepEqual(pc.last(), { yours: true, others: false }, "alone, it simply goes on");
  mac.say("ready");
  assert.deepEqual(mac.last(), { yours: false, others: true });
  pc.say("done");
  assert.equal(pc.last().yours, false);
  assert.equal(mac.last().yours, true);
  pc.say("done");
  assert.deepEqual(showing(), ["Mac"], "a turn can only be ended by the computer that has it");
  mac.say("done");
  assert.deepEqual(showing(), ["PC"]);
  assert.equal(old.socket.got.length, 0, "a version that does not know about turns hears nothing of them");
});

test("the next computer takes over from one that stops, leaves or falls asleep", () => {
  const { join, showing } = turns();
  const now = Date.now(), pc = join("PC", now - 300_000), mac = join("Mac", now - 200_000), box = join("Box", now - 150_000);
  for (const c of [pc, mac, box]) c.say("ready");
  pc.say("out");   // a game started, or Discord was closed
  assert.deepEqual(showing(), ["Mac"]);
  assert.equal(mac.last().yours, true);
  mac.leave();
  assert.deepEqual(showing(), ["Box"]);
  pc.say("ready");
  assert.deepEqual(showing(), ["Box"]);
  box.socket.heard = new Date(now - 140_000);
  pc.say("ready");
  assert.deepEqual(showing(), ["PC"]);
  assert.equal(pc.last().yours, true);
  box.socket.heard = new Date();   // awake again: it waits, and is told so
  box.say("done");
  assert.deepEqual(showing(), ["PC"]);
  assert.equal(box.last().yours, false);
});

test("a computer set to be the only one shown keeps the turn", () => {
  const { join, showing } = turns();
  const now = Date.now(), pc = join("PC", now - 3), mac = join("Mac", now - 2);
  pc.say("ready");
  mac.say("ready", true);
  assert.deepEqual(showing(), ["Mac"]);
  assert.equal(pc.last().yours, false);
  mac.say("done", true);
  assert.deepEqual(showing(), ["Mac"]);
  mac.say("out");
  assert.deepEqual(showing(), ["PC"]);
  assert.equal(nextTurn([]), null);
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

test("signing in sends a pass back to FetchCord on that computer, and only there", async () => {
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
