# Logo de Shapez.rust

L'icône de shapez.io (`electron/favicon.png` du [dépôt d'origine](https://github.com/tobspr-games/shapez.io),
GPL-3.0), dont le gris bleuté (`#8993B4`) est remplacé par l'orange de Rust
(« Rust Orange », `#D34516`, d'après la [charte de la Rust Foundation](https://rustfoundation.org/brand-guide/)).
Les parties blanches et les ombres ne changent pas.

| Fichier | Usage |
|---|---|
| `logo.png` | 512 × 512, README |
| `icon-256.png` | icône de la fenêtre (`crates/shapez_game/src/main.rs`) et favicon de la version web (`cargo xtask web`) |
| `menu-logo.png` | logo du menu principal (`crates/shapez_game/src/screens/main_menu`) : l'icône sur un disque sombre et le nom, aux mesures du logo d'origine |
| `logo.ico` | icône de l'exécutable Windows, de 16 à 256 px (`crates/shapez_game/build.rs`) |

Pour les régénérer depuis un clone de shapez.io (Python 3, Pillow et NumPy) :

```sh
python3 branding/recolor.py ../shapez.io/electron/favicon.png branding/logo.png
python3 -c "
from PIL import Image
im = Image.open('branding/logo.png')
im.resize((256, 256), Image.LANCZOS).save('branding/icon-256.png')
im.save('branding/logo.ico', sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])
"
```

Le nom du menu est dessiné en [Quicksand](https://github.com/google/fonts/tree/main/ofl/quicksand)
(SIL Open Font License 1.1), proche des lettres du logo d'origine :

```sh
python3 branding/menu_logo.py 'Quicksand[wght].ttf' branding/logo.png branding/menu-logo.png
```

`menu_background.sh` prépare la vidéo de fond du menu (`res/bg_render.webm` de shapez.io,
GPL-3.0), que Bevy ne sait pas lire, avec ffmpeg :

```sh
branding/menu_background.sh ../shapez.io/res/bg_render.webm crates/shapez_game/media/menu-background.jpg
```

« shapez » et son logo sont des marques de tobspr Games ; voir [`NOTICE`](../NOTICE).

`blueprint-library.svg` est l'icône de la collection de plans, dessinée pour ce projet dans le
style des icônes de shapez.io (une seule couleur, coins arrondis). Le jeu intègre sa version
PNG, `blueprint-library.png`, que Bevy sait lire.
