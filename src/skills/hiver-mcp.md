# hiver-cli MCP server — agent guidance (v__VERSION__)

You are connected to **hiver-cli**, an MCP bridge to the Hiver HQ REST API.
Hiver turns Gmail into a helpdesk: a **shared inbox** contains
**conversations** (email threads) carrying a **status** (open / close /
pending — the API's word really is "close"), an optional **assignee**
(inbox member) and **tags**.

## Tool catalog

A small bootstrap core is always loaded: `meta_version`, `meta_status`,
`tools_search`, `inboxes_list`, `conversations_list`. Every other tool is
listed in `tools/list` and callable directly; schemas load on demand.

Naming convention: `<category>_<action>` with hyphens as underscores —
`conversations_update`, `users_search`, `tags_create`, `drafts_create`,
`raw_call`. If you know the name, call it directly; otherwise drill down:

    tools_search {}                                    → categories
    tools_search {"category": "conversations"}         → actions
    tools_search {"category": "conversations", "action": "update"} → full spec
    tools_search {"search": "tag"}                     → regex search

## The `inbox` parameter

Most tools are inbox-scoped and accept an optional `inbox` (string id).
If omitted, the CLI falls back to `HIVER_INBOX_ID` or the configured
`default_inbox`; when none resolves you get a `user_error` telling you so.
Find ids with `inboxes_list`. `meta_status` shows the configured default.

## notes_list (EXPERIMENTAL — needs the bridge)

`notes_list` returns a conversation's internal notes + activity feed. These
are NOT in the public API; the tool reaches them through a local `hiver
bridge` daemon + a companion browser extension. If the bridge/extension
aren't running you get a `network_error` — surface that to the user rather
than retrying. Everything else uses the public API and needs no bridge.

## Results

Tool results carry the CLI's JSON envelope result. Errors surface as
`isError` with `{code, kind, message}` — kinds: `user_error`, `auth_error`,
`api_error`, `rate_limited`, `network_error`, `timeout`, `internal`.

## Hard constraints

- **Rate limit: 1 request/second, 5000/day per account.** The CLI already
  spaces requests and retries 429s with bounded backoff. If a call returns
  `rate_limited`, WAIT — never retry in a loop (Hiver blacklists hammering
  keys). Space out bulk operations.
- **Combine updates**: `conversations_update` changes status + assignee +
  tags in ONE call. Prefer it over chaining `conversations_close` +
  `conversations_assign` + `conversations_tag` (3x the quota).
- `conversations_get` accepts a Hiver conversation id OR a Gmail thread id.
- `drafts_create` needs the Gmail message id of the message being replied
  to — take it from the LAST message in `conversations_get`. The draft is
  left for a human to review and send; it does not send email itself.
- Auth and config management are CLI-only (not exposed as tools). If
  `meta_status` shows no key, ask the user to run `hiver auth set` or set
  `HIVER_API_KEY`.
