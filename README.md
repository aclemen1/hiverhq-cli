# hiver-cli

AI-native CLI + MCP server for the [Hiver HQ](https://hiverhq.com) shared-inbox
REST API, following the [AI Native CLI](https://github.com/aclemen1/ai-native-cli)
principles.

Hiver turns Gmail into a helpdesk: a **shared inbox** contains
**conversations** (email threads) carrying a **status** (open / close /
pending), an optional **assignee** and **tags**. `hiver` wraps the
[official Hiver API](https://developer.hiverhq.com/hiver-api) 1:1 — plus
single-purpose sugar verbs — and can serve the same surface over MCP.

## Install

```sh
cargo install --path .          # from a checkout
# or grab a release binary from GitHub Releases
```

## Quickstart

```sh
# 1. API key (created by a Hiver admin: Admin panel > Developer settings)
export HIVER_API_KEY=...        # or: hiver auth set   (stored 0600)

# 2. Pick a default inbox
hiver inboxes list
hiver config set default_inbox 4789

# 3. Work
hiver status --ping
hiver conversations list --sort-order desc --limit 50
hiver conversations get 572814608          # Hiver id or Gmail thread id
hiver conversations update 572814608 --status close --assignee bob@co.com --apply-tags triaged
hiver drafts create --body '<p>On it!</p>' --gmail-message-id 19f22f56e0318400
```

## The AI-native contract

Every action command prints exactly one JSON envelope on stdout:

```json
{"ok": true, "result": ...}
{"ok": false, "error": {"code": 1, "kind": "user_error", "message": "..."}}
```

- Action commands default to JSON; meta commands (`version`, `auth *`,
  `config *`, `skill show`) default to text. `--format json|text` overrides.
- Discover the surface without reading source: `hiver schema` →
  `hiver schema conversations` → `hiver schema conversations update`
  (3-level drill-down; every entry names the upstream REST method+path).
- The embedded agent skill ships inside the binary, version-locked:
  `hiver skill show`, `hiver skill install`.
- Escape hatch for unwrapped endpoints:
  `hiver raw GET inboxes/4789/tags --query limit=10`.

## Rate limits (owned by the CLI)

Hiver enforces **1 request/second** and **5000 requests/day** per account.
The client spaces its requests and retries 429s with bounded exponential
backoff (honouring `Retry-After`). `--no-retry` disables the backoff;
`--all` auto-paginates at the same pace, capped by `--max-items`.

## MCP server

```sh
claude mcp add hiver -- hiver mcp
```

JSON-RPC 2.0 over stdio. The tool catalog is derived from the same schema
registry as the CLI (`<category>_<action>`, e.g. `conversations_update`).
A bootstrap core (`meta_status`, `tools_search`, `inboxes_list`,
`conversations_list`, `meta_version`) is marked `anthropic/alwaysLoad`;
everything else loads on demand via `tools_search`. Credential management
(`auth`, `config`, `skill`) and the generic internal escape hatch (`ext`)
are deliberately not exposed over MCP; `notes` is.

## Internal endpoints via the bridge (EXPERIMENTAL)

Hiver's public API does not expose internal notes, the activity feed, and
a number of other in-app actions. Those endpoints live on `v2.hiverhq.com`
and are authenticated by the **browser session** (httpOnly cookie + a CSRF
token) — a headless CLI cannot call them. The `hiver bridge` daemon plus a
small companion Chrome extension close that gap: the extension, running in
your authenticated Hiver Gmail tab, relays generic calls through Hiver's
own `grexit.HiverAxios` (which signs them with the session). No secret is
ever extracted.

```
hiver notes list <id>   ──ws──▶  hiver bridge  ──ws──▶  extension
                                                          └▶ grexit.HiverAxios ▶ Hiver
```

Setup (one time):

1. Load the extension: `chrome://extensions` → enable Developer mode →
   "Load unpacked" → select the `extension/` folder. Do this in the Chrome
   profile where you're signed in to Hiver.
2. Keep a **Hiver Gmail tab open** (the relay runs there). After loading or
   updating the extension, **reload that tab** so the content scripts inject.

Run:

```sh
hiver bridge &                              # local WebSocket daemon (ws://127.0.0.1:8765)
hiver notes list 572814608 --inbox 4789     # notes + activity of a conversation
hiver ext call POST /follow --params '{"x_gm_thrid":"…"}'   # generic escape hatch (CLI-only)
```

Caveats: undocumented and unsupported by Hiver (may break without notice);
requires the Gmail tab open (Chrome blocks cross-site session cookies for a
background service worker, so the call must run in the page context). Only
`notes list` is a typed command today; everything else is reachable via
`ext call`, and new typed capabilities are one `ActionSpec` + one CLI arm.

## Development

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
HIVER_LIVE_TESTS=1 HIVER_API_KEY=... cargo test --test live   # read-only live probes
```

Integration tests run the real binary against a hand-rolled mock HTTP
server. See `CLAUDE.md` for the architecture map and how to add endpoints.

## Repo layout

- `src/` — the Rust CLI (public API surface, MCP server, bridge daemon/client).
- `extension/` — the companion MV3 Chrome extension for internal endpoints.

## License

MIT
