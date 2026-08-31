---
name: hiver
version: __VERSION__
description: >
  Drive a Hiver HQ helpdesk (shared Gmail inboxes) from the command line:
  list and read conversations, assign them to teammates, change status,
  manage tags, and prepare shared draft replies. Use when the user mentions
  Hiver, a shared/support mailbox managed in Hiver, conversation triage,
  or assignment/tag/status changes on helpdesk email.
---

# hiver — AI-native CLI for the Hiver HQ API

Hiver turns Gmail into a helpdesk: a **shared inbox** (e.g. support@company.com)
contains **conversations** (email threads) that carry a **status**
(open / close / pending — the API's word really is "close"), an optional
**assignee** (an inbox member) and **tags**. This CLI wraps the official Hiver REST API
(https://developer.hiverhq.com) 1:1, plus single-purpose sugar verbs.

## Contract

Every action command prints exactly one JSON envelope on stdout:

    {"ok": true, "result": ...}
    {"ok": false, "error": {"code": 1, "kind": "user_error", "message": "..."}}

Error kinds: `user_error` (fix your invocation), `auth_error` (key missing or
rejected), `api_error` (upstream 4xx/5xx, message included), `rate_limited`
(backoff exhausted — wait, do NOT loop), `network_error`, `timeout`,
`internal`. Meta commands (`version`, `skill show`, `auth *`, `config *`)
default to text; pass `--format json` for the envelope, `--format text` on
action commands for a human rendering.

## Setup

1. Key: `HIVER_API_KEY` env var, or `hiver auth set` (stored 0600 in
   `~/.config/hiver-cli/config.json`). Keys are created by a Hiver admin
   (Admin panel > Developer settings) and carry admin privileges.
2. Default inbox: most commands are inbox-scoped. Resolution:
   `--inbox <id>` flag > `HIVER_INBOX_ID` env > `hiver config set
   default_inbox <id>`. Find ids with `hiver inboxes list`.
3. Sanity check: `hiver status` (local, free) or `hiver status --ping`
   (one API call).

## Discover the surface

    hiver schema                      # categories
    hiver schema conversations       # actions in a category
    hiver schema conversations update # full spec: params, examples, HTTP call
    hiver schema --search 'tag'      # regex search

Every schema entry names the upstream REST method+path it wraps. For
endpoints not wrapped yet: `hiver raw <METHOD> <PATH> [--query k=v]
[--body <json>]`.

## Commands

    hiver inboxes list|get <id>
    hiver users list | users search <email>          # inbox members
    hiver tags list | tags search <name> | tags create <name> [--color] [--description]
    hiver conversations list [--limit N --sort-order desc --next-page <tok> | --all]
    hiver conversations get <id>                     # Hiver id OR Gmail thread id
    hiver conversations update <id> [--status open|close|pending]
        [--assignee <email>] [--apply-tags a,b] [--remove-tags c]
    hiver conversations close|open|pend <id>         # sugar
    hiver conversations assign <id> <email>          # sugar
    hiver conversations tag|untag <id> <tags...>     # sugar
    hiver drafts create --body <html> --gmail-message-id <id> [--reply-type reply|reply-all|forward]
    hiver raw <METHOD> <PATH> [--query k=v]... [--body <json>]

Pagination: list responses carry `pagination.next_page` (opaque token, null
at the end). Pass it back via `--next-page`, or use `--all` (auto-paginates,
capped by `--max-items`, default 500).

## Internal endpoints via the bridge (EXPERIMENTAL)

Some capabilities are NOT in the public API — they need the browser
session, reached through the local `hiver bridge` daemon + the companion
Chrome extension (see README). Prerequisites for all of them: `hiver bridge`
running, the extension loaded, a Hiver Gmail tab open.

    hiver notes list <id> | notes add <id> <text>        # internal notes + activity
    hiver conversations follow|unfollow <id>
    hiver conversations add-to-inbox <gmail_thread_id> --to <inbox_id> --yes
    hiver conversations remove-from-inbox <gmail_thread_id> --from <inbox_id> --yes
    hiver conversations move <gmail_thread_id> --to <inbox_id> [--from <inbox_id>] --yes
    hiver ext call <METHOD> <PATH>                       # generic internal escape hatch

`add-to-inbox` makes a Gmail conversation appear in a shared inbox it isn't
in yet (the public API has NO add/move operation — verified). It writes to a
SHARED inbox (visible to the whole team), so `--yes` is required. The
argument is the Gmail THREAD id (hex); the thread must live in the mailbox
of the browser's logged-in Hiver user.

WITNESS OF A SUCCESSFUL MOVE = the inbox's Gmail labels (and the Hiver UI),
NOT the API. `move`/`add-to-inbox` return a `conversation_id` (the Hiver id):
address the moved conversation by THAT, e.g. `conversations get
<conversation_id> --inbox <to>`. `conversations get` with the INPUT Gmail
thread id returns 404 — permanently, not a lag — because thread ids are
re-scoped to the target inbox's source user. A 404 there does NOT mean the
move failed. Undocumented/unsupported — prefer the public API whenever a
capability exists there.

## Hard constraints — read this

- **Rate limit: 1 request/second, 5000 requests/day per account.** The CLI
  spaces its own requests and retries 429s with bounded exponential backoff
  (respecting Retry-After). If a command still fails `rate_limited`, WAIT —
  do not retry in a loop. Hiver blacklists keys that hammer after 429s.
- **Never print or echo the API key.** `status` and `auth status` only ever
  show a redacted form. Don't cat the config file.
- Combine updates: `conversations update` can change status + assignee +
  tags in ONE call — prefer that over three sugar calls (3x the quota).
- `--all` on a big inbox costs one request per 100 items. Check
  `pagination`/`truncated` in the result before assuming you have everything.

## Recipes

Triage loop (find open unassigned, read, dispatch):

    hiver conversations list --sort-order desc --limit 50
    hiver conversations get <id>
    hiver conversations update <id> --assignee bob@co.com --apply-tags triaged --status pending

Reply via shared draft (draft is left for a human to review and send):

    hiver conversations get <id>           # take the LAST message's gmail id
    hiver drafts create --body '<p>...</p>' --gmail-message-id <that-id>

Tag garden (avoid duplicates):

    hiver tags search Urgent || hiver tags create Urgent --color '#e53935'

## Updating this skill

__UPDATE_SECTION__
