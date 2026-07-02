# hiverhq-cli — notes pour agents

CLI Rust `hiver` (crate `hiver-cli`) pour l'API Hiver HQ, patron AI-native
copié de `~/code/aclemen1/rstudio-cli`. VCS : **jj** (jamais git directement).

## Carte d'architecture

| Fichier | Rôle |
|---|---|
| `src/cli.rs` | Parser clap, flags globaux (`--format --inbox --timeout --no-retry`), dispatch, codes de sortie (0 / 1 user_error / 2 autres) |
| `src/schema.rs` | **Source de vérité unique** : registre `ActionSpec` (params, exemples, traçabilité `http`, `inbox_scoped`) + `browse()` partagé par `hiver schema` et MCP `tools_search` |
| `src/api.rs` | `HiverClient` : Bearer, throttle 1 req/s in-process, backoff 429 borné (max 3, `Retry-After` honoré), unwrap `{"data":…}`, mapping erreurs |
| `src/pagination.rs` | `PageArgs` (clap flatten) + `PAGE_PARAMS` (fragment de schéma) + `fetch_list` avec boucle `--all` |
| `src/output.rs` | Enveloppe `{ok, result\|error}`, `Reply::{Wrapped, Adaptive}` |
| `src/error.rs` | `ErrorKind`: user_error, auth_error, api_error, rate_limited, network_error, timeout, internal |
| `src/config.rs` | `~/.config/hiver-cli/config.json` (0600), précédence env > fichier |
| `src/commands/mcp.rs` | Serveur MCP stdio ; dispatch par subprocess de soi-même ; core `alwaysLoad` ; catégories auth/config/skill exclues |
| `src/skills/hiver{,-mcp}.md` | Skills embarqués (`include_str!`), placeholder `__VERSION__` substitué au rendu |

## Ajouter un endpoint

1. `ActionSpec` dans le module de la catégorie (avec `http: Some((méthode, chemin))`).
2. Variante clap dans l'enum `*Cmd` + bras dans `run()`.
3. Test d'intégration dans `tests/api_integration.rs` (mock server fait main, `tests/support/mod.rs`).
4. Rien d'autre : `schema`, `tools_search` et `tools/list` MCP dérivent du registre.

## Pièges connus (vérifiés contre la prod)

- Statut conversation : la valeur API est **`close`** (pas `closed`) —
  la doc marketing dit "closed". Le CLI normalise `closed` → `close`.
- `conversations get` renvoie un **array** dans `data` (pas un objet),
  avec `message_ids[]` (`gmail_message_id` + `hiver_message_id`) — c'est
  la source des ids pour `drafts create`.
- Attachments des shared drafts : format upstream non documenté ;
  `--attach` renvoie une erreur claire (« not yet supported »).
- Rate limit : 1 req/s + 5000 req/j par compte, 429 persistant = risque
  de blacklist de la clé. Ne JAMAIS écrire de boucle de retry au-dessus
  du client.

## Env vars de test

- `HIVER_BASE_URL` : rediriger vers le mock server.
- `HIVER_MIN_INTERVAL_MS` / `HIVER_RETRY_BASE_MS` : accélérer throttle/backoff.
- `HIVER_LIVE_TESTS=1` + `HIVER_API_KEY` : tests live (lecture seule uniquement).

## Préflight avant release

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
```

Version : `Cargo.toml` est la source unique (`env!("CARGO_PKG_VERSION")`).
Tout changement non trivial d'un skill embarqué justifie un bump de version
(lockstep binaire ↔ skill). Tag `v<version>` déclenche la release GitHub.
