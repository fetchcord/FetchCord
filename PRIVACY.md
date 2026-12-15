# Privacy

FetchCord has no accounts, no analytics and no telemetry. This page says
exactly what leaves your computer, and when.

## Rich Presence

FetchCord reads your hardware and system details on your computer and hands
the cards you set up to the Discord client running on the same machine.
Discord then shows them on your profile, to whoever can see your activity.
What appears is what you put on the cards; the settings page previews it.

Your hostname and user name are not on any default card.

## Downloads FetchCord makes

- **The database**, once at start and once a day: one file, `index.json`,
  from the project's published GitHub Pages site. The request carries FetchCord's version number
  and nothing about you or your hardware. Turn it off with `update_database = false`.
- **The version check**, once at start and once a day: FetchCord asks GitHub
  where the latest release is, and reads the version number from the
  answer. The request carries FetchCord's version number and nothing else.
  Turn it off with `check_updates = false`.
- **A new version**, when there is one: the background app downloads it and
  its checksum from GitHub. Turn it off with `install_updates = false`.
- **Logos** are not downloaded by FetchCord. Discord fetches them by address
  when it shows a card.

Like any web request, these reveal your IP address to the host (GitHub).

## /specs

Off until you choose **Link Discord** in the settings page.

**Linking.** A request appears in your Discord app (or, if Discord is not
open, in your browser after signing in there). You approve two things:
letting the service see who you are, and adding the commands to your
account. The service uses that once, to learn your Discord account ID, then
discards Discord's access token. It hands your FetchCord a pass (your account
ID with the service's signature), which is stored only on your computer, in
`specs-pass` next to the config file.

**While linked and running.** FetchCord keeps one connection open to the
service and shows the pass. The service holds that connection in memory,
together with the name of the computer (by default "Desktop" or "Laptop",
never the hostname) and whether it is your default. When FetchCord stops, that
is gone.

**Taking turns with the presence.** Your linked computers tell the service
when they have cards to show, when they have shown them once, and when they
stop, for example because a game started. The service answers whose turn it
is. The cards themselves are not sent, the reason for stopping is not said,
and whose turn it is is kept only with the open connection. With **Ignore the
others** in the settings, none of this is sent.

**When you type /specs.** Discord tells the service which account ran the
command. The service passes a one-time reply address to your FetchCord, which
reads the hardware at that moment and posts the card to Discord directly.
The hardware details do not pass through the service.

**When someone uses /specs-compare.** The person asked gets a message with
**Compare** and **Decline** buttons that only they can use. Until they press
Compare, nothing is read from either computer. When they do, both FetchCords
send the rows of their card to the service, which holds them in memory for
the moment it takes to build one message, sends that message to Discord and
keeps nothing. This is the only time hardware details pass through the
service. Rows you unticked are not sent, and **Allow comparisons** off means
your FetchCord never answers such a request.

**What the service stores:** nothing about any person or computer. Its
database has one row, recording which commands are registered with Discord.
There is no list of linked accounts and no log of commands kept by the
project. The service runs on Cloudflare Workers, which, like any host, sees
the IP addresses of connections to it. This is the same hosted relay used by
the earlier rigcord releases; the external service address and worker name
remain unchanged so existing links keep working.

**What Discord has:** the card, once posted, is a Discord message like any
other and is covered by Discord's own privacy policy. `/specs-private`
shows it only to you.

**Unlinking** deletes the pass from your computer. There is nothing to
delete anywhere else. To also remove the commands from your account, remove
FetchCord under *Authorized Apps* in Discord's settings.

## Files on your computer

All next to the config file (on Linux, `~/.config/fetchcord/`):

| File | What it is |
| --- | --- |
| `config.toml` | Your settings |
| `specs-pass` | The /specs pass, only if you linked |
| `running-port` | Where the running copy's settings page is, while it runs |

The settings page is served only to your own computer and needs a per-run
token, so other programs and websites cannot read or change it.

## Questions

Open an issue at <https://github.com/fetchcord/FetchCord/issues>.
