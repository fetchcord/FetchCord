// One of these exists per Discord account while that account has rigcord
// running somewhere. It holds the open connections to those computers, in
// memory only, and passes a /specs request on to one of them. It keeps no
// storage: when the last computer disconnects, nothing is left.

const MAX_COMPUTERS = 8;
const json = (body, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });

/** Which connected computer answers: the named one, else the one marked as
 * the default in rigcord, else whichever connected last. */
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

export class Live {
  constructor(ctx) {
    this.ctx = ctx;
    // Keep-alives are answered without waking this object up.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  computers() {
    return this.ctx.getWebSockets().map(socket => ({ ...socket.deserializeAttachment(), send: text => socket.send(text), socket }));
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (request.headers.get("upgrade") !== "websocket") {
      const body = request.method === "POST" ? await request.json() : {};
      const reply = answer(this.computers(), url.pathname, body);
      return reply ? json(reply) : json({ error: "not found" }, 404);
    }

    const name = url.searchParams.get("name") || "Computer";
    const others = this.computers();
    // A computer that reconnects replaces its old connection.
    for (const old of others.filter(c => c.name === name)) old.socket.close(1000, "replaced");
    if (others.filter(c => c.name !== name).length >= MAX_COMPUTERS) return json({ error: "too many computers" }, 409);

    const pair = new WebSocketPair();
    this.ctx.acceptWebSocket(pair[1]);
    pair[1].serializeAttachment({ name, main: url.searchParams.get("main") === "1", since: Date.now() });
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  webSocketMessage() {}
  webSocketClose(socket, code) { try { socket.close(code === 1005 ? 1000 : code); } catch { /* already closed */ } }
  webSocketError(socket) { try { socket.close(1011); } catch { /* already closed */ } }
}
