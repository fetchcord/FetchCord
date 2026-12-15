// The /specs service. It stores nothing about anyone.
//
// When someone runs /specs, Discord calls this service; it passes the
// request to that person's own running FetchCord over a connection FetchCord
// keeps open, and FetchCord posts the card to Discord itself. Hardware
// details never pass through here, and no account is recorded.
//
//   Discord   POST /interactions   signed with the application's key
//   browser   GET  /callback       the end of Discord's sign-in
//   FetchCord POST /v1/link        an approval given inside the Discord app
//   FetchCord GET  /v1/live        the open connection (a WebSocket)
//
// The one exception to "never pass through here" is /specs-compare: once
// the person asked has agreed, both computers' cards are held in memory
// for the moment it takes to build one message from them.

import { COMMANDS, register } from "./commands.js";
export { Live } from "./live.js";

const DISCORD = "https://discord.com/api/v10";
const EPHEMERAL = 64;
const LAYOUT = 1 << 15;   // a message made of components: headings, logos, dividers
const ICONS = "https://fetchcord.org/FetchCord/";

export default {
  async fetch(request, env, ctx) {
    try {
      return await route(request, env, ctx);
    } catch (error) {
      console.error(error);
      return json({ error: "something went wrong" }, 500);
    }
  },
};

async function route(request, env, ctx) {
  const url = new URL(request.url);
  // A HEAD request (how link checkers ask whether a page exists) gets the
  // same answer as GET; the runtime leaves the body off.
  const method = request.method === "HEAD" ? "GET" : request.method;
  switch (`${method} ${url.pathname}`) {
    case "POST /interactions": return interactions(request, env, ctx);
    case "GET /callback": return callback(url, env);
    case "POST /v1/link": return link(request, env);
    case "GET /v1/about": return json({ client_id: env.DISCORD_CLIENT_ID });
    case "GET /v1/live": return live(request, url, env);
    case "GET /privacy": return privacy();
    case "GET /": return home(env);
    default: return json({ error: "not found" }, 404);
  }
}

/* ---------- helpers ---------- */

const json = (body, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const escapeHtml = s => String(s).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const page = (title, text, status = 200) => new Response(
  `<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width">` +
  `<title>${escapeHtml(title)}</title><body style="font:16px system-ui;background:#15161a;color:#e6e6ea;` +
  `display:grid;place-items:center;min-height:100vh;margin:0"><main style="max-width:32rem;padding:2rem">` +
  `<h1 style="font-size:1.25rem">${escapeHtml(title)}</h1><p style="color:#a0a2ad">${escapeHtml(text)}</p></main>`,
  { status, headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });

const hex = bytes => [...new Uint8Array(bytes)].map(b => b.toString(16).padStart(2, "0")).join("");
function unhex(text) {
  if (typeof text !== "string" || text.length % 2 || /[^0-9a-f]/i.test(text)) return null;
  return Uint8Array.from(text.match(/../g) ?? [], pair => parseInt(pair, 16));
}
const clean = (value, max, lines = false) => typeof value === "string"
  ? value.replace(lines ? /[\u0000-\u0009\u000b-\u001f\u007f]/g : /[\u0000-\u001f\u007f]/g, " ").trim().slice(0, max) : "";

/* ---------- proof of who a FetchCord install belongs to ---------- */

// Instead of remembering who linked, the service hands FetchCord a pass:
// the account ID with the service's signature on it. FetchCord shows the pass
// when it connects, and the signature is all that is checked. Nothing about
// the account is written down here. Resetting the client secret voids every
// pass.
const signingKey = env => crypto.subtle.importKey(
  "raw", new TextEncoder().encode(env.DISCORD_CLIENT_SECRET), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);
const signed = id => new TextEncoder().encode(`rigcord-specs-pass:${id}`);

export async function pass(env, id) {
  return `${id}.${hex(await crypto.subtle.sign("HMAC", await signingKey(env), signed(id)))}`;
}

/** The account a pass belongs to, or null if it is not one of ours. */
export async function holder(env, text) {
  const match = /^(\d{15,22})\.([0-9a-f]{64})$/.exec(text ?? "");
  if (!match || !env.DISCORD_CLIENT_SECRET) return null;
  const genuine = await crypto.subtle.verify("HMAC", await signingKey(env), unhex(match[2]), signed(match[1]));
  return genuine ? match[1] : null;
}

/* ---------- linking ---------- */

// FetchCord opens Discord's sign-in itself, with `state` naming the port of
// its own settings page on that computer and a one-time word only it knows.
// The pass goes straight back to that page; no third place ever holds it.
async function callback(url, env) {
  const code = url.searchParams.get("code");
  const state = /^(\d{2,5})\.([0-9a-f]{32})$/.exec(url.searchParams.get("state") ?? "");
  const port = state ? Number(state[1]) : 0;
  if (!code || !state || port < 1024 || port > 65535) {
    return page("Not linked", "Discord did not confirm the sign-in. Start again from FetchCord's settings page.", 400);
  }
  if (!env.DISCORD_CLIENT_SECRET) {
    return page("Not linked", "The service has no Discord client secret yet, so it cannot check sign-ins. " +
      "Whoever runs it needs to set DISCORD_CLIENT_SECRET.", 503);
  }
  const id = await account(env, code, `${url.origin}/callback`);
  if (!id) return page("Not linked", "Discord refused the sign-in. Start again from FetchCord's settings page.", 400);
  // Discord's access token and the answer are dropped here; only the pass leaves.
  const back = new URL(`http://127.0.0.1:${port}/api/share/done`);
  back.search = new URLSearchParams({ word: state[2], pass: await pass(env, id) });
  return new Response(null, { status: 302, headers: { location: back.toString(), "cache-control": "no-store" } });
}

/** Trade Discord's one-time approval code for the account ID it was given
 * for, or null. Discord's access token is dropped as soon as that is known. */
async function account(env, code, redirect) {
  const basic = btoa(`${env.DISCORD_CLIENT_ID}:${env.DISCORD_CLIENT_SECRET}`);
  const form = new URLSearchParams({ grant_type: "authorization_code", code });
  if (redirect) form.set("redirect_uri", redirect);
  const exchanged = await fetch(`${DISCORD}/oauth2/token`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded", authorization: `Basic ${basic}` },
    body: form,
  });
  if (!exchanged.ok) return null;
  const { access_token: access } = await exchanged.json();
  const who = await fetch(`${DISCORD}/users/@me`, { headers: { authorization: `Bearer ${access}` } });
  if (!who.ok) return null;
  const id = String((await who.json()).id ?? "");
  return /^\d{15,22}$/.test(id) ? id : null;
}

// The other way to link: the user approved in a popup inside their Discord
// app, which gave FetchCord a one-time code. No browser is involved.
async function link(request, env) {
  if (!env.DISCORD_CLIENT_SECRET) return json({ error: "the service has no Discord client secret yet" }, 503);
  let code;
  try { code = (await request.json()).code; } catch { /* handled below */ }
  if (typeof code !== "string" || !/^[A-Za-z0-9]{10,100}$/.test(code)) return json({ error: "no approval code" }, 400);
  const id = await account(env, code, null);
  return id ? json({ pass: await pass(env, id) }) : json({ error: "Discord did not accept the approval" }, 400);
}

/* ---------- FetchCord's open connection ---------- */

const computersOf = (env, id) => env.LIVE.get(env.LIVE.idFromName(id));

async function live(request, url, env) {
  const header = request.headers.get("authorization") ?? "";
  const id = await holder(env, header.startsWith("Bearer ") ? header.slice(7) : "");
  if (!id) return json({ error: "not linked" }, 401);
  if (request.headers.get("upgrade") !== "websocket") return json({ error: "expected a WebSocket" }, 426);
  const inner = new URL("https://live/connect");
  inner.search = new URLSearchParams({ name: clean(url.searchParams.get("name"), 32) || "Computer",
    main: url.searchParams.get("main") === "1" ? "1" : "0" });
  return computersOf(env, id).fetch(new Request(inner, request));
}

/* ---------- Discord's side ---------- */

async function interactions(request, env, ctx) {
  const body = await request.text();
  const key = unhex(env.DISCORD_PUBLIC_KEY), signature = unhex(request.headers.get("x-signature-ed25519"));
  const timestamp = request.headers.get("x-signature-timestamp") ?? "";
  let genuine = false;
  if (key && signature && timestamp) {
    const imported = await crypto.subtle.importKey("raw", key, { name: "Ed25519" }, false, ["verify"]);
    genuine = await crypto.subtle.verify("Ed25519", imported, signature, new TextEncoder().encode(timestamp + body));
  }
  if (!genuine) return new Response("bad signature", { status: 401 });

  const interaction = JSON.parse(body);
  if (interaction.type === 1) return json({ type: 1 });   // Discord's ping
  const user = interaction.member?.user ?? interaction.user;
  const computers = computersOf(env, String(user.id));
  const options = Object.fromEntries((interaction.data?.options ?? []).map(o => [o.name, o.value]));
  const wanted = clean(options.computer, 32);

  if (interaction.type === 4) {   // filling in the `computer` option
    const { names } = await (await computers.fetch("https://live/names")).json();
    const typed = wanted.toLowerCase();
    const choices = names.filter(n => n.toLowerCase().includes(typed)).slice(0, 25).map(n => ({ name: n, value: n }));
    return json({ type: 8, data: { choices } });
  }
  const say = content => json({ type: 4, data: { content, flags: EPHEMERAL, allowed_mentions: { parse: [] } } });
  if (interaction.type === 3) return answered(interaction, String(user.id), env, ctx, say);
  if (interaction.type !== 2) return json({ error: "unsupported" }, 400);
  if (interaction.data.name === "specs-compare") return compare(interaction, String(user.id), env, say);

  const hidden = interaction.data.name === "specs-private";
  if (interaction.data.name !== "specs" && !hidden) return say("Unknown command.");

  const asked = await (await computers.fetch("https://live/ask", { method: "POST",
    body: JSON.stringify({ computer: wanted, application: interaction.application_id, token: interaction.token }) })).json();
  if (asked.offline) {
    return say("FetchCord is not running on any computer linked to your account. Start it, or link it first: " +
      "open FetchCord's settings page and choose **Link Discord**.");
  }
  if (asked.unknown) return say(`No running computer called "${wanted}". Running now: ${asked.names.join(", ")}.`);
  // "Thinking…" until that computer posts the card, which it does itself.
  return json({ type: 5, data: { flags: hidden ? EPHEMERAL : 0 } });
}

/* ---------- privacy page ---------- */

// The short version of PRIVACY.md in the repository, for Discord's
// "Privacy Policy URL" and for anyone who wants to know before linking.
const PRIVACY = [
  ["What this service stores", "Nothing about any person or computer. Its database has one row, recording which commands are registered with Discord. There is no list of linked accounts and no log of commands."],
  ["Linking", "You sign in to Discord once. The service learns your Discord account ID, discards Discord's access token, and hands your FetchCord a signed pass that is kept only on your computer."],
  ["While FetchCord runs", "FetchCord keeps one connection open to this service. The service holds it in memory with the name you gave the computer. When FetchCord stops, that is gone."],
  ["With several computers", "Your linked computers take turns with the presence. They tell this service when they are ready, done or stopping, and it answers whose turn it is. The cards themselves are not sent."],
  ["When you type /specs", "Discord tells this service which account ran the command. The service passes a one-time reply address to your FetchCord, which reads the hardware and posts the card to Discord itself. Hardware details do not pass through this service."],
  ["When someone uses /specs-compare", "The person asked gets buttons only they can use. Nothing is read from either computer until they press Compare. Then both FetchCord installs send their card to this service, which holds the two in memory for the moment it takes to build one message, and keeps nothing. This is the only time hardware details pass through this service, and each person can switch it off in FetchCord."],
  ["Others involved", "The posted card is a Discord message, covered by Discord's privacy policy. The service runs on Cloudflare Workers, which like any host sees the IP addresses of connections."],
  ["Unlinking", "Unlink in FetchCord's settings deletes the pass from your computer. There is nothing to delete here. Remove FetchCord under Authorized Apps in Discord to take the commands off your account."],
  ["Source and contact", "Everything is open source: https://github.com/fetchcord/FetchCord. Questions go to its issue tracker."],
];
function privacy() {
  const body = PRIVACY.map(([title, text]) =>
    `<h2 style="font-size:1rem;margin:1.5rem 0 .25rem">${escapeHtml(title)}</h2><p style="color:#a0a2ad;margin:0">${escapeHtml(text)}</p>`).join("");
  return new Response(
    `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width">` +
    `<title>FetchCord /specs: privacy</title><body style="font:16px/1.5 system-ui;background:#15161a;color:#e6e6ea;margin:0">` +
    `<main style="max-width:38rem;margin:0 auto;padding:3rem 1.5rem"><h1 style="font-size:1.4rem;margin:0">Privacy of FetchCord's /specs</h1>${body}</main>`,
    { headers: { "content-type": "text/html; charset=utf-8" } });
}

/* ---------- comparing two computers ---------- */

const running = async (env, id) => (await (await computersOf(env, id).fetch("https://live/names")).json()).names.length > 0;

// Step one: whoever ran the command gets a message asking the other person,
// with two buttons only that person can use. Nothing about either computer
// has been read yet.
async function compare(interaction, asker, env, say) {
  const other = String(interaction.data.options?.find(o => o.name === "with")?.value ?? "");
  if (!/^\d{15,22}$/.test(other)) return say("Pick who to compare with.");
  if (other === asker) return say("Pick someone other than yourself.");
  if (interaction.data.resolved?.users?.[other]?.bot) return say("Apps do not have a computer to compare.");
  if (!await running(env, asker)) {
    return say("FetchCord is not running on any computer linked to your account. Start it, or link it first: " +
      "open FetchCord's settings page and choose **Link Discord**.");
  }
  if (!await running(env, other)) return say(`<@${other}> does not have FetchCord running and linked right now.`);
  return json({ type: 4, data: {
    content: `<@${asker}> would like to compare computers with <@${other}>. Only <@${other}> can answer.`,
    allowed_mentions: { users: [other] },
    components: [{ type: 1, components: [
      { type: 2, style: 3, label: "Compare", custom_id: `cmp:yes:${asker}:${other}` },
      { type: 2, style: 2, label: "Decline", custom_id: `cmp:no:${asker}:${other}` },
    ] }],
  } });
}

// Step two: a button was pressed. Only the person who was asked counts, and
// only their yes makes either FetchCord hand over its card.
async function answered(interaction, clicker, env, ctx, say) {
  const match = /^cmp:(yes|no):(\d{15,22}):(\d{15,22})$/.exec(interaction.data?.custom_id ?? "");
  if (!match) return say("That button is not one of mine.");
  const [, answer, asker, other] = match;
  if (clicker !== other) return say(`Only <@${other}> can answer this.`);
  const update = content => json({ type: 7, data: { content, components: [], allowed_mentions: { parse: [] } } });
  if (answer === "no") return update(`<@${other}> declined to compare computers with <@${asker}>.`);
  ctx.waitUntil(post(interaction, asker, other, env).catch(error => console.error(error)));
  return update(`Comparing the computers of <@${asker}> and <@${other}>…`);
}

// Both cards are held here, in memory, only for as long as it takes to put
// them into one message.
async function post(interaction, asker, other, env) {
  const ask = async id => (await computersOf(env, id).fetch("https://live/collect")).json();
  const [mine, theirs] = await Promise.all([ask(asker), ask(other)]);
  console.log(`comparison: ${[mine, theirs].filter(got => got.card).length} of 2 cards arrived`);
  const missing = [[asker, mine], [other, theirs]].filter(([, got]) => !got.card).map(([id, got]) => got.offline
    ? `<@${id}> no longer has FetchCord running.`
    : `The FetchCord of <@${id}> did not answer. Is that computer awake? Comparing also needs an up-to-date FetchCord with **Allow comparisons** on.`);
  const body = missing.length
    ? { content: missing.join("\n"), components: [], allowed_mentions: { parse: [] } }
    // Discord only takes the newer layout if the older parts are emptied.
    : { content: null, embeds: [], flags: LAYOUT, allowed_mentions: { parse: [] },
        components: sideBySide(asker, mine.card, other, theirs.card, await icons()) };
  const sent = await fetch(`${DISCORD}/webhooks/${interaction.application_id}/${interaction.token}/messages/@original`, {
    method: "PATCH", headers: { "content-type": "application/json" }, body: JSON.stringify(body),
  });
  if (!sent.ok) console.error("Discord did not take the comparison:", sent.status);
}

// The public icon list, the same one every FetchCord downloads. The whole list
// is fetched, so nothing about either computer is in the request. Without
// it the comparison simply has no logos.
async function icons() {
  try {
    const got = await fetch(`${ICONS}index.json`, { cf: { cacheTtl: 3600 }, signal: AbortSignal.timeout(2000) });
    return got.ok ? await got.json() : null;
  } catch { return null; }
}

/** The logo for a system: the entry whose pattern covers most of its name. */
function logo(list, system) {
  let best = { length: 0, icon: list?.generic?.os };
  for (const entry of list?.categories?.os ?? []) {
    for (const pattern of entry.icon ? entry.match ?? [] : []) {
      let found;
      try { found = new RegExp(pattern, "i").exec(system); } catch { continue; }
      if (found && found[0].length > best.length) best = { length: found[0].length, icon: entry.icon };
    }
  }
  return typeof best.icon === "string" && /^icons\/[\w./?=-]+$/.test(best.icon) ? ICONS + best.icon : null;
}

// Values are written by the two computers, so none may start a heading or a
// quote of its own, and each is kept to one line.
const plain = value => (value ?? "").split("\n").map(line => line.replace(/^[\s#>*-]+/, "").trim()).filter(Boolean);
const start = value => plain(value)[0]?.split(" · ")[0] ?? "";
const joined = (parts, by) => parts.filter(Boolean).join(by).slice(0, 200);
const several = lines => lines.length > 3 ? [...lines.slice(0, 2), `${lines.length - 2} more`] : lines;
const capacity = value => /\/ ([\d.]+ [MGT]iB)/.exec(value ?? "")?.[1];

/** One computer: its name, its owner and what is in it. What is only true
 * this second (load, temperature, battery) and the long tails (kernel, build
 * number, single drives) are left to /specs. */
function computer(id, card, rows, list) {
  const row = name => rows.get(name);
  const memory = capacity(row("Memory")), storage = capacity(row("Storage"));
  const lines = [
    `### ${clean(card.title, 32) || "Computer"}`,
    joined([`<@${id}>`, start(row("System")).replace(/ \([^()]*\)$/, ""), start(row("Desktop"))], " · "),
    start(row("Processor")) && `**${start(row("Processor")).slice(0, 120)}**`,
    // On an Apple chip the graphics are the processor; saying it once is enough.
    joined(several(plain(row("Graphics")).filter(line => !/\d% used|\d °C|[MGT]iB \/ /.test(line) && line !== start(row("Processor")))), ", "),
    joined([memory && `${memory} memory`, storage && `${storage} storage`], ", "),
    joined(several(plain(row("Displays")).map(line => line.replace(/^.*: (?=\d+x\d+)/, ""))), ", "),
    start(row("Computer")).replace(/, [^,()]* ports\)$/, ")").slice(0, 120),
  ].filter(Boolean);
  const since = joined([row("Uptime") && `Up ${start(row("Uptime"))}`, row("Installed") && `Installed ${start(row("Installed"))}`], " · ");
  if (since) lines.push(`-# ${since}`);
  const text = { type: 10, content: lines.join("\n") };
  const url = logo(list, start(row("System")));
  return url ? { type: 9, components: [text], accessory: { type: 11, media: { url } } } : text;
}

/** One message from two cards: each computer with its logo, then the verdict. */
export function sideBySide(first, a, second, b, list = null) {
  const rows = card => new Map((Array.isArray(card.fields) ? card.fields : []).slice(0, 16)
    .map(field => [clean(field?.name, 40), clean(field?.value, 480, true)]).filter(([name, value]) => name && value));
  const left = rows(a), right = rows(b), divider = { type: 14, spacing: 2 };
  const parts = [computer(first, a, left, list), divider, computer(second, b, right, list)];
  const ruling = verdict(first, left, second, right);
  if (ruling) parts.push(divider, { type: 10, content: `### Verdict\n${ruling}` });
  return [{ type: 17, accent_color: 0x7b86f5, components: parts }];
}

// What the two cards can be judged on: the row, how to read a number out of
// it, what having more of it means, and how far apart two values have to be
// to count. Memory needs the most room: what a system reports leaves out
// what the hardware keeps, so two 64 GB computers can show 62.5 and 64.0.
const SIZES = { MiB: 1, GiB: 1024, TiB: 1024 ** 2 };
function total(value) {   // the second half of "8.9 GiB / 62.5 GiB"
  const match = /\/ (\d{1,6}(?:\.\d{1,2})?) (MiB|GiB|TiB)\b/.exec(value);
  return match && match[1] * SIZES[match[2]];
}
function awake(value) {   // "3d 4h", "4h 12m", "12m", in minutes
  const match = /^(?:(\d{1,5})d)? ?(?:(\d{1,2})h)? ?(?:(\d{1,2})m)?$/.exec(value);
  const [days, hours, minutes] = (match ?? []).slice(1).map(n => Number(n ?? 0));
  return match && value ? days * 1440 + hours * 60 + minutes : null;
}
function age(value) {   // "412 days ago"
  const match = /^(\d{1,5}) days? ago$/.exec(value);
  return match && Number(match[1]);
}
const CONTESTS = [
  ["Memory", total, "🧠", "Most memory", 0.06],
  ["Storage", total, "💾", "Most storage", 0.02],
  ["Uptime", awake, "⏰", "Longest without a reboot", 0.02],
  ["Installed", age, "🏠", "Longest without reinstalling", 0.02],
];

/** The closing lines of a comparison: who wins what. A row that either
 * computer leaves out is not judged. */
function verdict(first, left, second, right) {
  const lines = [], winners = [];
  let remark = "";
  for (const [row, read, emoji, title, margin] of CONTESTS) {
    const a = read(left.get(row) ?? ""), b = read(right.get(row) ?? "");
    if (a === null || b === null) continue;
    const winner = Math.abs(a - b) <= Math.max(a, b) * margin ? null : a > b ? first : second;
    winners.push(winner);
    lines.push(`${emoji} ${title}: ${winner ? `<@${winner}>` : "a tie"}`);
    const days = Math.floor(Math.max(a, b) / 1440);
    if (row === "Uptime" && days >= 30) remark = `\n-# ${days} days without a reboot? Please reboot.`;
  }
  if (winners.length >= 3 && winners[0] && winners.every(id => id === winners[0])) lines.push(`🏆 A clean sweep for <@${winners[0]}>!`);
  return lines.length ? lines.join("\n") + remark : "";
}

/* ---------- home page ---------- */

// Opening the home page makes sure Discord knows the current commands. The
// secret needed for that is already here, so nobody types it a second time.
// The only thing kept is a mark saying which commands were registered.
async function home(env) {
  const about = "This is the service behind the /specs command of FetchCord. It stores nothing about anyone.";
  if (!env.DISCORD_CLIENT_SECRET) return page("FetchCord /specs", `${about} It is not set up yet: no client secret.`);
  const wanted = hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(COMMANDS))));
  const have = await env.DB.prepare("SELECT value FROM meta WHERE name = 'commands'").first();
  if (have?.value === wanted) return page("FetchCord /specs", `${about} Its commands are registered.`);
  try {
    const names = await register(env.DISCORD_CLIENT_ID, env.DISCORD_CLIENT_SECRET);
    await env.DB.prepare("INSERT INTO meta (name, value) VALUES ('commands', ?) ON CONFLICT (name) DO UPDATE SET value = excluded.value")
      .bind(wanted).run();
    return page("FetchCord /specs", `${about} Registered just now: ${names.join(", ")}.`);
  } catch (error) {
    console.error(error);
    return page("FetchCord /specs", `${about} Discord did not accept its client secret, so the commands are not registered.`, 502);
  }
}
