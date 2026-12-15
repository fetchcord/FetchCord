# Icon database

One TOML file per entry: `db/<category>/<id>.toml`. Images go in `db/icons/<category>/`.

Categories: `os`, `cpu`, `gpu`, `terminal`, `shell`, `de`, `wm`, `host`, `chassis`.

## Adding an entry

```bash
cargo run -p db --bin dbc -- new os "CachyOS"
```

That writes `db/os/cachyos.toml`. Add a square image (png, jpg, webp or gif, at most 512 KiB) at `db/icons/os/cachyos.png`, uncomment the `icon` line, then check your work:

```bash
cargo run -p db --bin dbc -- check
cargo run -p db --bin dbc -- match os "CachyOS Linux"
```

## Fields

| Field | Required | Meaning |
| --- | --- | --- |
| `name` | yes | Display name, e.g. `"Arch Linux"`. |
| `match` | yes | Regexes, matched case-insensitively anywhere in the detected string. Use `\b` so `arch` does not match `archlabs`. |
| `icon` | no | File name inside `db/icons/<category>/`. |
| `priority` | no | Tie-breaker, higher wins. Default 0. |
| `app_id` | no | Legacy Discord application inherited from the original FetchCord. Do not use for new entries. |

When several entries match, the highest `priority` wins, then the longest matched text, so file order never matters.

The original FetchCord tables' generic fallback ids (whose only pattern is `unknown`) and its bare `terminal` fallback are intentionally not mirrored here: an unmatched value should simply have no entry.
