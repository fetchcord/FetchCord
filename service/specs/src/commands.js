// The commands the application offers, usable in servers, DMs and group
// chats, whether the app was added to a server or to a person's account.
const everywhere = { integration_types: [0, 1], contexts: [0, 1, 2] };
const computer = { type: 3, name: "computer", autocomplete: true,
  description: "Which of your computers (default: the one you marked in FetchCord)" };

export const COMMANDS = [
  { name: "specs", description: "Post the hardware of your computer, read live by FetchCord", ...everywhere, options: [computer] },
  { name: "specs-private", description: "Show the hardware of your computer only to you", ...everywhere, options: [computer] },
  { name: "specs-compare", description: "Put your computer next to someone else's, if they agree", ...everywhere,
    options: [{ type: 6, name: "with", description: "Who to compare with (they need FetchCord running too)", required: true }] },
];

/** Tell Discord about the commands, replacing whatever was registered. */
export async function register(id, secret) {
  const api = "https://discord.com/api/v10";
  const granted = await fetch(`${api}/oauth2/token`, {
    method: "POST",
    headers: { "content-type": "application/x-www-form-urlencoded", authorization: `Basic ${btoa(`${id}:${secret}`)}` },
    body: new URLSearchParams({ grant_type: "client_credentials", scope: "applications.commands.update" }),
  });
  if (!granted.ok) throw new Error(`Discord refused the credentials: ${granted.status} ${await granted.text()}`);
  const { access_token } = await granted.json();
  const put = await fetch(`${api}/applications/${id}/commands`, {
    method: "PUT",
    headers: { "content-type": "application/json", authorization: `Bearer ${access_token}` },
    body: JSON.stringify(COMMANDS),
  });
  if (!put.ok) throw new Error(`Discord refused the commands: ${put.status} ${await put.text()}`);
  return (await put.json()).map(command => "/" + command.name);
}
