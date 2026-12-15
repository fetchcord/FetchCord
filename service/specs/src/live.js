// One of these exists per Discord account while that account has FetchCord
// running somewhere. It holds the open connections to those computers, in
// memory only, and passes a /specs request on to one of them. It keeps no
// storage: when the last computer disconnects, nothing is left.

const MAX_COMPUTERS = 8;
const json = (body, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

/** Which connected computer answers: the named one, else the one marked as
 * the default in FetchCord, else whichever connected last. */
export function pick(computers, wanted) {
  const newest = list => list.reduce((best, c) => (!best || c.since > best.since ? c : best), null);
  if (wanted) return computers.find(c => c.name.toLowerCase() === wanted.toLowerCase()) ?? null;
  return newest(computers.filter(c => c.main)) ?? newest(computers);
}

/** Handle a question from the Worker about this account's computers.
 * `computers` are `{ name, main, since, send }`. */
export function answer(computers, path, body) {
  const names = computers.map(c => c.name);
  if (path === "/names") return { names };
  if (path === "/ask") {
    if (!computers.length) return { offline: true };
    const chosen = pick(computers, body.computer);
    if (!chosen) return { unknown: true, names };
    // The computer gets the one-time reply token and answers Discord itself.
    chosen.send(JSON.stringify({ ask: { application: body.application, token: body.token } }));
    return { asked: chosen.name };
  }
  return null;
}

/** Ask for a card and wait for the answer: first the default computer, and
 * whenever `wait` passes without one, the next computer as well. The first
 * card to arrive is used. `pending` maps request ids to the functions that
 * settle them. */
export function collect(computers, pending, wait = 4000) {
  const order = [];
  for (let left = computers; left.length && order.length < 3; left = left.filter(c => !order.includes(c))) order.push(pick(left, ""));
  if (!order.length) return Promise.resolve({ offline: true });
  const id = crypto.randomUUID();
  return new Promise(resolve => {
    let timer;
    const settle = result => { clearTimeout(timer); pending.delete(id); resolve(result); };
    const next = () => {
      const computer = order.shift();
      if (!computer) return settle({ silent: true });
      timer = setTimeout(next, wait);
      // A connection that just broke must not end the search.
      try { computer.send(JSON.stringify({ want: { id } })); } catch { /* the next one is asked after the wait */ }
    };
    pending.set(id, card => settle({ card }));
    next();
  });
}

// FetchCord says hello every 30 seconds. A computer that went to sleep or lost
// its network leaves a connection that looks open but stays quiet.
const QUIET = 100_000;

/** Whether a computer was heard from recently. */
export const awake = (heard, since, now) => now - Math.max(heard ?? 0, since) < QUIET;

/** A message from a computer: hand a card to whoever is waiting for it. */
export function deliver(pending, text) {
  let message;
  try { message = JSON.parse(text); } catch { return; }
  const card = message?.card;
  if (card && typeof card.id === "string") pending.get(card.id)?.(card);
}

/* ---------- taking turns with the presence ---------- */

// Several computers of one account would all show their cards at once. The
// ones that want to share say "ready"; one of them has the turn and shows
// its cards once through, says "done", and the next one goes on. What is
// kept for this is a few words on the open connection itself: `turn` (null,
// "waiting" or "showing") and `only`. No cards pass through here.
//
// Nothing here runs on a clock. Waiting computers repeat "ready" every so
// often, and that is when one that fell asleep during its turn loses it.

/** Who has the turn after something changed. `computers` are those heard
 * from recently, as `{ name, since, turn, only }`; `done` is the one that
 * just finished. Null when nobody is ready. */
export function nextTurn(computers, done = null) {
  const ready = computers.filter(c => c.turn).sort((a, b) => a.since - b.since || a.name.localeCompare(b.name));
  // A computer set to be the only one shown goes before all others.
  const only = ready.filter(c => c.only).at(-1);
  if (only) return only;
  const showing = ready.find(c => c.turn === "showing");
  if (showing && showing.name !== done?.name) return showing;
  if (!done) return ready[0] ?? null;
  return ready.find(c => c.since > done.since || (c.since === done.since && c.name.localeCompare(done.name) > 0)) ?? ready[0] ?? null;
}

/** What a computer says about its turn, or null if this is something else. */
export function turnWord(text) {
  let message;
  try { message = JSON.parse(text); } catch { return null; }
  const turn = message?.turn;
  return ["ready", "done", "out"].includes(turn?.state) ? { state: turn.state, only: turn.only === true } : null;
}

export class Live {
  constructor(ctx) {
    this.ctx = ctx;
    this.pending = new Map();   // comparisons waiting for a card; memory only
    // Keep-alives are answered without waking this object up.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  /** Every open connection, also of computers that have gone quiet. */
  connections() {
    return this.ctx.getWebSockets().map(socket => ({ ...socket.deserializeAttachment(), send: text => socket.send(text), socket }));
  }

  /** The computers that can be asked right now. */
  computers() {
    const now = Date.now();
    return this.connections().filter(c => awake(this.ctx.getWebSocketAutoResponseTimestamp(c.socket)?.getTime(), c.since, now));
  }

  /** Settle whose turn it is and tell the computers it concerns. `from` is
   * the one that spoke and always gets an answer. */
  settle(from = null, done = null, gone = null) {
    const all = this.connections().filter(c => c.socket !== gone);
    const here = this.computers().filter(c => c.socket !== gone);
    const next = nextTurn(here, done);
    const others = here.filter(c => c.turn).length > 1;
    for (const c of all.filter(c => c.turn)) {
      const turn = c.socket === next?.socket ? "showing" : "waiting";
      const { name, main, since, only } = c;
      if (turn !== c.turn) c.socket.serializeAttachment({ name, main, since, only, turn });
      if (turn === c.turn && c.socket !== from) continue;
      try { c.send(JSON.stringify({ turn: { yours: turn === "showing", others } })); } catch { /* it is gone; the next "ready" moves on */ }
    }
  }

  turn(socket, { state, only }) {
    const { name, main, since, turn } = socket.deserializeAttachment();
    const now = state === "out" ? null : turn ?? "waiting";
    socket.serializeAttachment({ name, main, since, only, turn: now });
    // Only the computer whose turn it is can end it.
    this.settle(socket, state === "done" && turn === "showing" ? { name, since } : null);
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (request.headers.get("upgrade") !== "websocket") {
      if (url.pathname === "/collect") return json(await collect(this.computers(), this.pending));
      const body = request.method === "POST" ? await request.json() : {};
      const reply = answer(this.computers(), url.pathname, body);
      return reply ? json(reply) : json({ error: "not found" }, 404);
    }

    const name = url.searchParams.get("name") || "Computer";
    const others = this.connections();
    // A computer that reconnects replaces its old connection.
    for (const old of others.filter(c => c.name === name)) old.socket.close(1000, "replaced");
    if (others.filter(c => c.name !== name).length >= MAX_COMPUTERS) return json({ error: "too many computers" }, 409);

    const pair = new WebSocketPair();
    this.ctx.acceptWebSocket(pair[1]);
    pair[1].serializeAttachment({ name, main: url.searchParams.get("main") === "1", since: Date.now() });
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  webSocketMessage(socket, message) {
    if (typeof message !== "string") return;
    const word = turnWord(message);
    if (word) this.turn(socket, word); else deliver(this.pending, message);
  }
  webSocketClose(socket, code) {
    try { socket.close(code === 1005 ? 1000 : code); } catch { /* already closed */ }
    this.settle(null, null, socket);
  }
  webSocketError(socket) {
    try { socket.close(1011); } catch { /* already closed */ }
    this.settle(null, null, socket);
  }
}
