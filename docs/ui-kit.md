# Kit d'interface des menus

Les menus du portage reproduisent ceux de shapez 1.5.7. Les captures de référence et le
découpage du travail sont dans les fichiers du projet, `reference-ui/` (`LOTS.md`,
`BRIEFS.md`). Ce document décrit les briques communes, dans
`crates/shapez_game/src/ui_kit/` (palette et texte dans `mod.rs`, puis `buttons.rs`,
`dialogs.rs`, `controls.rs`, `screens.rs`, `search.rs`, `copy_text.rs` et `dark_invert.rs`) et
`state.rs`. Tout s'importe depuis `crate::ui_kit`.

## Palette et tailles

- `ui_kit::colors` : couleurs de `src/css/variables.scss` (`BLUE`, `GREEN`, `RED`, `MODS`,
  `THEME`, `MAIN_BG`, `MODAL_VEIL`…).
- `ui_kit::Palette` (`LIGHT`, `DARK`, `OLED`) : fonds, textes, interrupteurs selon le thème des
  paramètres. Dans un système : `ui: UiPalette` puis `ui.get()`.
- `ui_kit::font` : tailles de police du CSS (`SUPER_HEADING` 25, `HEADING` 19, `TEXT` 16,
  `PLAIN` 13, `SMALL` 10, `BUTTON` 14).
- Toutes les tailles sont des pixels CSS passés par `ScaledNode` / `ScaledFont`
  (`hud/hud_scale.rs`) : écrire `s.px(10.0)` là où le CSS dit `@include S(…, 10px)`.

## Briques

| Fonction | Équivalent CSS / JS | Réaction |
|---|---|---|
| `text(valeur, taille, couleur)`, `upper(texte)` | texte, `text-transform: uppercase` | — |
| `styled_button(ButtonStyle, libellé, taille)` | `.styledButton` (bleu, vert, rouge, violet, sombre, grisé) | `On<Activate>` sur l'entité |
| `icon_button(image, taille)` | boutons-icônes | `On<Activate>` |
| `HoverFade { rest, hover }` | `&:hover { opacity }` | automatique |
| `spawn_dialog(commands, palette, DialogSpec)` → `DialogParts` | `Dialog` de `core/modal_dialog_elements.js` | `DialogDismissed` sur `root` à la fermeture |
| `dialog_button(style, libellé, Some(KeyCode::Escape))` | bouton de dialogue avec pastille « ESC » / « ⏎ » | la touche l'active |
| `spawn_confirm_dialog(…)` | « Confirmez la suppression » | `Activate` sur le bouton de confirmation |
| `spawn_choice_dialog(commands, palette, titre, options, courant)` | `EnumSetting.modify`, choix de la langue | `ChoiceMade { index }` sur l'entité renvoyée |
| `toggle(actif)` | `.value.checkbox` | `On<ValueChange<bool>>` ; l'état suit `Checked` |
| `slider(valeur)` | `RangeSetting` | `On<ValueChange<f32>>` (0 à 1) |
| `count_slider(valeur, min, max)` | aucun (portage) : curseur de nombres entiers | `On<ValueChange<f32>>`, arrondi à l'entier |
| `copy_text(CopyText, taille, couleur)` | aucun (portage) : texte copié au clic | automatique, avec confirmation |
| `text_field(valeur, max, palette)` | champ de texte | `EditableText` de l'entité |
| `spawn_search_field(…)`, `spawn_header_search(…)`, `search_matches(recherche, textes)` | aucun (portage) : recherche d'une liste | `Changed<SearchQuery>` sur le champ |
| `list_scrollbar(cible, palette)` | barre de défilement du navigateur | automatique |
| `DarkThemeInvert`, `OledLighten` | `@include DarkThemeInvert` ; éclaircissement propre au thème OLED | automatique |
| `screen_root`, `screen_header`, `back_button`, `screen_title`, `screen_panel` | écrans « ← OPTIONS » | `Activate` sur le bouton retour |
| `side_tab(libellé, actif, palette)` | `.category` des options | `Activate` |
| `spawn_setting_row(parent, palette, titre, description)` → entité du contrôle | `.setting` | — |
| `enum_button(valeur, palette)` | `.value.enum` | `Activate`, puis `spawn_choice_dialog` |

Un dialogue modal (`Modal`) coupe les entrées de la partie (caméra, placement, édition,
câbles, touches F/G) tant qu'il est ouvert ; Échap et Entrée vont au dernier dialogue
ouvert puis sont retirées de l'entrée. Marquer `InGameDialog` un dialogue de la partie pour
qu'il se ferme quand on la quitte.

## Overlays de la partie

`state::MenuOverlay` (`None`, `Pause`, `Settings`, `Keybindings`) : Échap en partie ouvre
le menu pause (`MenuOverlay::Pause`) et le referme ; le bouton engrenage du HUD fait de
même. Tant qu'un overlay est ouvert, la simulation est en pause et la partie ne reçoit
plus d'entrées.

Les écrans des paramètres et des contrôles s'affichent soit comme états à part (depuis le
menu principal), soit par-dessus la partie : `state::Screen::Settings.visible(état,
overlay)`, `Screen::open`, `state::screen_back`.

## Réglages

`settings::Settings` contient tous les réglages de `application_settings.js` avec leurs
valeurs par défaut. Les réglages à liste de choix implémentent `settings::EnumChoice`
(`ALL`, `id()`, `label()` traduit, `value()` numérique).
