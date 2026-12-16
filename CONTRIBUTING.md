# Contribuer à Shapez.rust

## Vérifications automatiques

Une seule commande lance tout ce que vérifie la CI :

```sh
cargo xtask lint          # vérifie, sans rien modifier
cargo xtask lint --fix    # reformate le Rust et le TOML, puis vérifie le reste
cargo xtask lint --fast   # sans clippy ni rustdoc (quelques secondes)
```

| Outil | Fichiers | Configuration |
|---|---|---|
| `cargo fmt` | Rust | style par défaut de rustfmt |
| `cargo clippy -D warnings` | Rust | `[workspace.lints]` de `Cargo.toml`, seuils dans `clippy.toml` |
| `cargo doc` (`RUSTDOCFLAGS=-D warnings`) | commentaires de doc | liens cassés ou vers des éléments privés interdits |
| `taplo fmt` | TOML | `.taplo.toml` |
| `yamllint --strict` | traductions `crates/shapez_game/i18n`, workflows | `.yamllint.yaml` |
| `actionlint` | `.github/workflows` | aucune |

`taplo`, `yamllint` et `actionlint` sont facultatifs en local : absents, `cargo xtask
lint` saute l'étape avec un avertissement, et la CI la fait de toute façon. Pour les
installer :

```sh
cargo install --locked taplo-cli
pipx install yamllint          # ou : pip install --user yamllint
go install github.com/rhysd/actionlint/cmd/actionlint@latest   # ou le paquet de votre système
```

### Hooks git

```sh
cargo xtask install-hooks
```

Branche les hooks de `.githooks/` dans votre clone : `cargo xtask lint --fast` avant
chaque commit, `cargo xtask lint` avant chaque push. Pour passer outre une fois :
`git commit --no-verify` ou `git push --no-verify`. Pour les retirer :
`git config --unset core.hooksPath`.

## Conventions

- **Langues.** Identifiants, noms de tests et clés de traduction en anglais ;
  commentaires, documentation et messages de commit en français. Aucun texte visible
  par le joueur dans le code : tout passe par l'i18n (`port-en.yaml` et `port-fr.yaml`
  gardent exactement les mêmes clés, un test le vérifie).
- **YAML.** Les clés et valeurs qu'un lecteur YAML 1.1 prendrait pour des booléens
  (`on`, `off`, `yes`, `no`…) s'écrivent entre guillemets.
- **Lints.** Pas de `#[allow(...)]` : écrire `#[expect(lint, reason = "…")]`, qui
  signale de lui-même quand il ne sert plus. Les systèmes Bevy ont droit à 16
  paramètres (`clippy.toml`) ; au-delà, ou pour un groupe de paramètres qui reviennent
  ensemble, utiliser `#[derive(SystemParam)]`.
- **Simulation.** `shapez_core`, `shapez_sim`, `shapez_save` et `shapez_render_shapes`
  ne dépendent pas de Bevy (la CI le vérifie) et la simulation reste déterministe.
- **Nom.** Le projet s'appelle « Shapez.rust » dans tout ce qui est visible (fenêtre,
  page web, menus, documentation). `shapez-rs` reste l'identifiant technique des
  dossiers de données, du stockage web et des archives : ne pas le changer, les joueurs
  perdraient leurs sauvegardes et leurs paramètres.
- **Tests qui lisent les assets.** Un test qui a besoin des fichiers importés par
  `cargo xtask import-assets` est marqué `#[ignore = "nécessite cargo xtask
  import-assets"]` et échoue si ces fichiers manquent, plutôt que de passer sans rien
  vérifier. La CI les lance après import : `cargo test --workspace --lib --bins --tests
  -- --ignored`.
