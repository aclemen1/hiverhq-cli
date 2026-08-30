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
| `src/commands/mcp.rs` | Serveur MCP stdio ; dispatch par subprocess de soi-même ; core `alwaysLoad` ; catégories auth/config/skill/ext exclues (notes exposé) |
| `src/commands/bridge.rs` | Daemon `hiver bridge` (WebSocket sync tungstenite, sans tokio, threads + lecture non-bloquante) + client WS (`call`) pour les endpoints internes |
| `src/commands/ext.rs` | `hiver ext call <METHOD> <PATH>` : relais interne générique (escape hatch, CLI-only) |
| `src/commands/notes.rs` | `hiver notes list` : notes + activité d'une conversation, via le pont |
| `extension/` | Extension Chrome MV3 (relais content-script `grexit.HiverAxios` dans un onglet Gmail Hiver) : `manifest.json`, `background.js` (client WS), `content_iso.js`, `content_main.js` |
| `src/skills/hiver{,-mcp}.md` | Skills embarqués (`include_str!`), placeholder `__VERSION__` substitué au rendu |

## Pont endpoints internes (EXPERIMENTAL)

L'API publique (`api2`, clé) ne couvre pas notes/activité/follow/snooze/etc.
Ces endpoints vivent sur `v2.hiverhq.com/gx/ext/*` et sont authentifiés par
**cookie de session httpOnly + token CSRF** — inatteignables en headless.

Chaîne : `CLI ──ws──▶ hiver bridge ──ws──▶ extension ──▶ grexit.HiverAxios ▶ Hiver`.

Faits établis par rétro-ingénierie (extension Hiver) et vérifiés en prod :
- L'appel réel : `POST v2.hiverhq.com/gx/ext/refresh-thread-notes`, cookies +
  `_csrf_token` dans le corps, **pas** de Bearer. `grexit.HiverAxios` assemble
  base URL + cookies + CSRF (`window.grexit.csrf_token`) + email
  (`grexit.USEREMAIL`).
- Le fetch cross-site depuis un **service worker** MV3 n'emporte pas les
  cookies (politique cookies-tiers Chrome) → l'appel DOIT tourner dans une
  **page web** (content-script), d'où l'onglet Gmail requis.
- `x_gm_thrid` = le `gmail_thread_id` hex exposé par l'API publique.
- Après (re)chargement de l'extension, **recharger l'onglet Gmail** (les
  content scripts ne s'injectent pas dans les onglets déjà ouverts ; un
  changement de hash SPA ne suffit pas).

Ajouter une capacité interne : 1 `ActionSpec` (catégorie `notes`/nouvelle,
`http: Some((méthode, chemin_interne))`) + 1 bras clap appelant
`bridge::call(bridge_url, method, path, params, email, timeout)`. Le relais
est générique ; `ext call` couvre déjà tout endpoint interne ad hoc.

Capacités internes exposées (chemins relatifs, params via grexit) :
- Notes/activité : `POST /refresh-thread-notes`, `POST /notes/addNote`.
- Follow : `PUT /follow`, `DELETE /unfollow`.
- **Appartenance boîte** (`conversations add-to-inbox/remove-from-inbox/move`) :
  `POST /sm/{inbox_id}/threads/{gmail_thread_id}/add` et `.../remove`, params
  `{fromprevpane:0, cv_view_on:1, email}`. Validé bout-en-bout en prod.
  Écriture visible par l'équipe → garde-fou `--yes` obligatoire.
  **Scoping** : le `gmail_thread_id` passé est celui de l'utilisateur Hiver
  connecté au navigateur (grexit). Après ajout, la conversation apparaît sous
  un thread id *différent* dans la boîte cible (scopé sur son source user) —
  vérifier via `conversations list --inbox <cible>` (par id Hiver), pas via
  `get` avec l'id d'entrée quand les source users diffèrent.

Vérifié : l'API publique **n'a aucun** verbe d'ajout/déplacement de conversation.
`POST /inboxes/{id}/conversations` existe (route présente : 500, pas 404) mais est
un **stub cassé** — 500 systématique pour tout corps / content-type / type de boîte.
Ne pas re-tenter de bâtir dessus ; l'ajout d'un thread existant vit sur `/sm/.../add`.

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

## Release (repo CLI → tap Homebrew)

Version : `Cargo.toml` est la source unique (`env!("CARGO_PKG_VERSION")`).
Tout changement non trivial d'un skill embarqué justifie un bump de version
(lockstep binaire ↔ skill).

1. Préflight : `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
   - Le CI utilise `dtolnay/rust-toolchain@stable` (souvent plus récent que le
     rustc local) et `clippy -D warnings` : `rustup update stable && rustup run
     stable cargo clippy --all-targets -- -D warnings` avant de tag, sinon un
     lint récent (ex. `question_mark`) casse le CI sans apparaître en local.
2. Bump `version` dans `Cargo.toml`, `cargo build` (met à jour Cargo.lock), commit jj, push.
3. Tag : `git tag v<X.Y.Z> <commit> && git push origin v<X.Y.Z>` (seule
   exception git autorisée). Le workflow Release build 4 targets et publie
   les tarballs. NB : plus de runners macOS Intel — `x86_64-apple-darwin`
   est compilé sur `macos-latest` (ARM).
4. Tap `aclemen1/homebrew-tap`, fichier `Formula/hiver-cli.rb` — via l'API
   GitHub, pas de clone local :

   ```sh
   # sha256 des 4 tarballs
   gh release download v<X.Y.Z> --repo aclemen1/hiverhq-cli && shasum -a 256 *.tar.gz
   # bump version + 4 sha256 + version du `test do`, puis :
   file_sha=$(gh api repos/aclemen1/homebrew-tap/contents/Formula/hiver-cli.rb --jq '.sha')
   gh api --method PUT repos/aclemen1/homebrew-tap/contents/Formula/hiver-cli.rb \
     --field message="chore: bump hiver-cli to X.Y.Z" \
     --field content="$(base64 -i hiver-cli.rb)" --field sha="$file_sha"
   ```

5. Vérifier : `brew update && brew upgrade hiver-cli && hiver version && brew test hiver-cli`.
