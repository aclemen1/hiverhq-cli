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
(`auth`, `config`, `skill`) is deliberately not exposed over MCP.

## Development

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
HIVER_LIVE_TESTS=1 HIVER_API_KEY=... cargo test --test live   # read-only live probes
```

Integration tests run the real binary against a hand-rolled mock HTTP
server (no dev-dependencies). See `CLAUDE.md` for the architecture map.

## License

MIT
