# The /specs service

A small Cloudflare Worker that lets FetchCord users post their computer's
hardware in Discord with `/specs`.

**It stores nothing about anyone.** When someone runs `/specs`, Discord
calls this service; the service passes the request to that person's own
running FetchCord, over a connection FetchCord keeps open, and FetchCord posts the
card to Discord itself. Hardware details never pass through here, and no
account is recorded. The database holds one row, saying which commands were
last registered with Discord.

The consequence: `/specs` works while FetchCord is running on a linked
computer, and says so when it is not.

## Commands

- `/specs` posts the card for everyone in the chat.
- `/specs-private` shows it only to you.

- `/specs-compare @someone` asks that person, with buttons only they can
  use, and on their yes posts both computers in one message. For that
  message alone, both cards pass through the service, in memory.

The first two take an optional `computer`, filled in from the computers that are
running right now. Without it, the computer marked **Default computer** in
FetchCord answers, or else the one that connected last.

## Taking turns

Computers linked to the same account take turns with the presence. Each says
`{"turn": {"state": "ready"}}` when it has cards to show, `"done"` when it
has shown them once and `"out"` when it stops; the service answers
`{"turn": {"yours": true}}` or `false`. Whose turn it is is kept on the open
connection, and no cards are sent. A computer that has been silent for 100
seconds loses its turn as soon as a waiting one speaks up, which each does
every 30 seconds. FetchCord versions from before this hear nothing of it.

## How it knows whose FetchCord is whose

Linking asks the user for approval once, in a popup inside their Discord
app or, failing that, through Discord's sign-in in the browser. The service
then hands FetchCord a
*pass*: the Discord account ID with the service's signature (HMAC-SHA256,
keyed with the client secret). The pass goes from Discord's sign-in straight
to FetchCord's settings page on that computer and is kept there, in
`specs-pass` next to the config. FetchCord shows it when it connects, and the
signature is all the service checks. Discord's access token is discarded as
soon as the account ID is known.

Unlinking deletes the pass on that computer; there is nothing to delete
anywhere else. Resetting the client secret voids every pass at once.

Commands from Discord are accepted only with Discord's signature (Ed25519).

## Testing

Needs Node 22 or newer; nothing to install.

```bash
node --test "test/*.test.mjs"
```

To run the real thing locally, with its relay and WebSockets:

```bash
echo 'DISCORD_CLIENT_SECRET=local-test' > .dev.vars
```

```bash
npx wrangler d1 execute rigcord-specs --local --file schema.sql
```

```bash
npx wrangler dev --local
```

## Deploying your own

You need a Cloudflare account (the free plan is enough) and a Discord
application.

1. `npx wrangler login`
2. `npx wrangler d1 create rigcord-specs`, and copy the `database_id` into
   `wrangler.toml`. Set `DISCORD_CLIENT_ID` and `DISCORD_PUBLIC_KEY` there
   too (both are public values, from the application's General Information
   page).
3. `npx wrangler d1 execute rigcord-specs --remote --file schema.sql`
4. `npx wrangler deploy`. It prints the address.
5. In the Cloudflare dashboard, open the Worker's **Settings → Variables and
   Secrets** and add a secret named `DISCORD_CLIENT_SECRET` with the client
   secret from the application's OAuth2 page.
6. In the Discord developer portal: set **Interactions Endpoint URL** to
   `<address>/interactions`, add `<address>/callback` under **OAuth2 →
   Redirects**, and enable **User Install** under **Installation**.
7. Open `<address>/` once. It registers the commands and says so.
8. Point FetchCord at it: `specs_url = "<address>/"` in the config, or
   `DEFAULT_SPECS_URL` in `crates/cli/src/config.rs` for a build of your own.
