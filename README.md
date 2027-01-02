<p align="center"><img src="branding/logo.png" alt="Logo de Shapez.rust" width="160"></p>

# Shapez.rust

Shapez.rust est une réécriture en Rust, avec le moteur [Bevy](https://bevy.org) 0.20, du jeu
d'automatisation [shapez.io](https://github.com/tobspr-games/shapez.io) (shapez 1). La
simulation est portée depuis le code JavaScript d'origine et vérifiée contre lui. Le plan
complet du projet est dans [`docs/plan-rust-bevy.md`](docs/plan-rust-bevy.md).

> [!IMPORTANT]
> **Projet non officiel.** Shapez.rust est un projet de fan, ni affilié ni approuvé par
> tobspr Games. Le jeu d'origine, [shapez.io](https://github.com/tobspr-games/shapez.io)
> (shapez 1), est créé par tobspr Games et ses contributeurs ; ses
> sprites, sons et traductions, importés par `cargo xtask import-assets`, leur
> appartiennent. Comme lui, ce projet est distribué sous licence
> [GPL-3.0-or-later](#licence).

## Sommaire

- [Démarrer](#démarrer)
  - [1. Installer Rust](#1-installer-rust)
  - [2. Installer les dépendances système](#2-installer-les-dépendances-système)
  - [3. Récupérer le code](#3-récupérer-le-code)
  - [4. Importer les assets du jeu d'origine](#4-importer-les-assets-du-jeu-dorigine)
  - [5. Lancer le jeu](#5-lancer-le-jeu)
    - [Modes de jeu](#modes-de-jeu)
    - [Raccourcis de construction](#raccourcis-de-construction)
    - [Visualiseur de formes](#visualiseur-de-formes)
  - [6. Lancer les tests](#6-lancer-les-tests)
- [Distribuer le jeu](#distribuer-le-jeu)
  - [Version web](#version-web)
- [Compiler pour Windows depuis Linux](#compiler-pour-windows-depuis-linux)
- [Variables d'environnement](#variables-denvironnement)
- [Sauvegardes](#sauvegardes)
  - [Importer et exporter](#importer-et-exporter)
- [Paramètres](#paramètres)
- [Organisation du code](#organisation-du-code)
- [Oracle JS](#oracle-js)
- [Licence](#licence)

## Démarrer

En résumé, il faut : Rust via `rustup`, les dépendances système de Bevy pour votre
plateforme, ce dépôt, et un clone du **code source** de shapez.io pour en copier les
images, sons et traductions. La première compilation prend plusieurs minutes, car Bevy
est volumineux ; les suivantes sont rapides.

### 1. Installer Rust

Installez [rustup](https://rustup.rs). Vous n'avez pas besoin de choisir une version de
Rust : le fichier [`rust-toolchain.toml`](rust-toolchain.toml) fixe la version utilisée
(1.97.1, avec `rustfmt` et `clippy`), et `rustup` la télécharge automatiquement à la
première commande `cargo` lancée dans le dépôt.

Linux et macOS :

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Windows : téléchargez et lancez `rustup-init.exe` depuis [rustup.rs](https://rustup.rs),
ou utilisez winget :

```powershell
winget install --id Rustlang.Rustup
```

Sous Windows, lisez d'abord la section [Windows](#windows) ci-dessous : il faut choisir
entre les outils MSVC et GNU avant de compiler.

### 2. Installer les dépendances système

#### Linux

Bevy a besoin d'un compilateur C, de `pkg-config`, des en-têtes ALSA (son), udev
(manettes) et Wayland/xkbcommon (fenêtre et clavier). Il faut aussi un pilote graphique
compatible Vulkan, déjà présent sur la plupart des bureaux (paquet Mesa).

Debian, Ubuntu et dérivées (ce sont les paquets installés par la CI) :

```sh
sudo apt install build-essential pkg-config libasound2-dev libudev-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-0
```

Fedora :

```sh
sudo dnf install gcc-c++ pkgconf-pkg-config alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel libxkbcommon-x11
```

Arch Linux :

```sh
sudo pacman -S --needed base-devel alsa-lib systemd-libs wayland libxkbcommon libxkbcommon-x11
```

Pour d'autres distributions, la liste de référence est
[`linux_dependencies.md`](https://github.com/bevyengine/bevy/blob/main/docs/linux_dependencies.md)
dans le dépôt de Bevy.

#### macOS

Seuls les outils en ligne de commande de Xcode sont nécessaires :

```sh
xcode-select --install
```

#### Windows

Rust propose deux chaînes de compilation sous Windows. **MSVC est recommandée** : c'est la
cible par défaut de `rustup` et celle que Bevy teste en priorité.

**Option A : MSVC (recommandée)**

1. Installez les *Build Tools for Visual Studio 2022* avec la charge de travail
   « Développement Desktop en C++ » (elle inclut le compilateur MSVC et le SDK Windows).
   En une commande :

   ```powershell
   winget install --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
   ```

   Si Visual Studio est déjà installé, ajoutez simplement cette charge de travail depuis
   Visual Studio Installer.
2. Installez `rustup` en gardant le choix par défaut (`x86_64-pc-windows-msvc`).
3. Ouvrez un **nouveau** terminal pour que `cargo` soit dans le `PATH`.

**Option B : GNU (MinGW)**

À utiliser si vous ne voulez pas installer les outils Microsoft.

1. Installez [MSYS2](https://www.msys2.org), puis, dans le terminal « MSYS2 UCRT64 » :

   ```sh
   pacman -S --needed mingw-w64-ucrt-x86_64-gcc
   ```

2. Ajoutez `C:\msys64\ucrt64\bin` au `PATH` de Windows.
3. Indiquez à `rustup` d'utiliser la cible GNU par défaut :

   ```powershell
   rustup set default-host x86_64-pc-windows-gnu
   ```

Avec GNU, n'utilisez pas `--features dev` : le lien dynamique de Bevy dépasse la limite de
symboles exportés d'une DLL MinGW.

### 3. Récupérer le code

Le jeu n'embarque pas les images, sons et traductions de shapez.io : on les copie depuis
le **dépôt de code source** de shapez.io (le dossier qui contient `res_raw/`, `res/` et
`translations/`), et non depuis une version installée du jeu (Steam ou autre), qui ne
contient pas ces fichiers sous cette forme.

Le plus simple est de cloner les deux dépôts côte à côte, dans un même dossier parent :

```sh
mkdir shapez && cd shapez
git clone https://github.com/Flyns157/Shapez.rust.git
git clone https://github.com/tobspr-games/shapez.io.git
cd Shapez.rust
```

Vous obtenez cette arborescence, où le clone de shapez.io est trouvé automatiquement à
l'emplacement par défaut `../shapez.io` :

```text
shapez/
├── Shapez.rust/   ← ce dépôt, où l'on lance les commandes
└── shapez.io/     ← code source du jeu d'origine
```

Si vous placez le clone ailleurs, indiquez son chemin dans la variable `SHAPEZ_JS_ROOT`
(voir [Variables d'environnement](#variables-denvironnement)). Un clone placé
directement dans ce dépôt, sous `Shapez.rust/shapez.io/`, est ignoré par git ; il faut
alors `SHAPEZ_JS_ROOT=shapez.io`.

> [!NOTE]
> Le clone de shapez.io n'est utile que pour importer les assets et pour régénérer les
> vecteurs de test de l'[oracle JS](#oracle-js). La compilation, les tests (`cargo test`)
> et la CI n'en ont pas besoin : les vecteurs de test sont versionnés dans ce dépôt.

### 4. Importer les assets du jeu d'origine

```sh
cargo xtask import-assets
```

Cette commande copie les sprites, effets sonores, polices et traductions dans `assets/`
(ignoré par git, sauf son README) et liste ce qui a été copié dans `assets/IMPORTED.txt`. Elle
convertit aussi la police du jeu du format WOFF2 au format TTF, seul lu par Bevy : si vous
aviez importé les assets avant cette conversion, relancez la commande, sinon le jeu
utilise la police par défaut de Bevy, sans accents. Ajoutez
`--music` pour importer aussi les musiques, qui pèsent environ 185 Mo :

```sh
cargo xtask import-assets --music
```

Ajoutez `--fonts` pour télécharger aussi les polices Noto (SIL Open Font License 1.1,
environ 23 Mo, dans `assets/fonts-noto/`). La police du jeu ne couvre que l'alphabet
latin : elles servent au chinois, au japonais, au coréen, au russe, à l'ukrainien et à
l'hébreu. Le téléchargement passe par `curl`, présent sous Linux, macOS et Windows 10 et
suivants ; les fichiers déjà présents ne sont pas retéléchargés.

```sh
cargo xtask import-assets --fonts
```

Avec un clone placé ailleurs, définissez `SHAPEZ_JS_ROOT` pour la commande :

```sh
SHAPEZ_JS_ROOT=/chemin/vers/shapez.io cargo xtask import-assets
```

```powershell
$env:SHAPEZ_JS_ROOT = "C:\chemin\vers\shapez.io"
cargo xtask import-assets
```

Si le clone est introuvable, la commande s'arrête avec le message « jeu d'origine
introuvable » et le chemin qu'elle a essayé.

### 5. Lancer le jeu

```sh
cargo run
```

La fenêtre du jeu s'ouvre sur le menu principal. Pour le développement, la feature `dev`
active le lien dynamique de Bevy (recompilation plus rapide) et ses outils de debug :

```sh
cargo run --features dev
```

Pour une version optimisée :

```sh
cargo run --release
```

Le binaire produit est `target/release/shapez_game` (`shapez_game.exe` sous Windows).

#### Modes de jeu

« Nouvelle partie » demande le mode de jeu, la seed de la carte (vide pour la tirer au
hasard) et si la carte a des gisements. Ces choix sont enregistrés avec la partie et ne
changent plus. Les sauvegardes faites avant l'arrivée des modes sont en survie.

- **Survie** : le jeu normal, à vitesse normale.
- **Créatif** : un bac à sable, sans tutoriel.
  - Tous les bâtiments, la couche des câbles et le copier-coller sont disponibles dès le
    début. Coller un plan est gratuit.
  - Les boutons - et + du hub retirent ou ajoutent un niveau. Dans le menu des
    améliorations, --, -, + et ++ retirent ou ajoutent 10 ou 1 paliers à une famille, ou à
    toutes à la fois ; deux autres boutons les mettent toutes au maximum ou à zéro.
  - Le **producteur de formes** sort sans fin l'item du signal reçu par son connecteur,
    comme le mod [« Item Producer »](https://mod.io/g/shapez/m/item-producer).
  - Un clic sur un stockage propose de le vider ou de le remplir, comme le mod
    [« Fill Storages »](https://mod.io/g/shapez/m/fill-storages). S'il est vide, le jeu
    demande avec quoi le remplir.
  - La vitesse va de x0,1 à x4, au clavier. La barre du temps met en pause et avance ou
    recule de 1 ou 10 ticks, dans l'esprit du mod
    [« Pause »](https://mod.io/g/shapez/m/pause). On peut remonter jusqu'à 60 ticks, ou moins
    selon l'option « Ticks à garder » (catégorie « Performances »). Reculer annule aussi les
    actions faites pendant ces ticks.
  - Avec un plan en main, T le retourne de gauche à droite et Maj+T de haut en bas, comme le
    mod [« Reflection »](https://mod.io/g/shapez/m/blueprint-reflection) de Stone_Mason. Les
    convoyeurs, câbles, tunnels, répartiteurs, fusionneurs, peintres simples et transistors
    restent raccordés. Les bâtiments sans version miroir (découpeur, empileur, mélangeur,
    filtre…) gardent leur place, mais leurs entrées ou sorties sont à revoir : un message dit
    combien sont concernés.

Le retour en arrière fait tourner une seconde simulation, en retard de quelques ticks, sur un
autre cœur du processeur : elle ne ralentit pas la partie. Pour 50 000 bâtiments, la mémoire
augmente d'environ 20 Mo. La version web n'a qu'un seul fil : chaque tick y demande environ
deux fois plus de calcul. L'option « Retour en arrière en mode créatif » (catégorie
« Performances ») le désactive et retire les boutons « -10 » et « -1 » de la barre du temps.

#### Raccourcis de construction

| Action | Raccourci |
|---|---|
| Sélectionner une zone | Ctrl + glisser (ajouter Maj pour étendre la sélection) |
| Sélectionner sur les deux calques à la fois (bâtiments et câbles), pour les copier, couper ou supprimer ensemble | Ctrl + Alt + glisser |
| Sélectionner un convoyeur ou un câble entier, tunnels compris (le câble sur la couche câbles) | Alt + clic (ajouter Maj pour étendre la sélection) |
| Supprimer la sélection | Suppr ou X |
| Vider les items de la sélection | B |
| Inverser la couleur des câbles de la sélection (créatif) | N |
| Copier, couper, coller un plan | Ctrl+C, Ctrl+X, Ctrl+V (débloqué au niveau 12, payé en formes de plan) |
| Changer la variante du bâtiment en main (la dernière choisie est retenue pour chaque bâtiment) | T, ou clic sur la variante sous le panneau d'information |
| Ouvrir la collection de plans (si l'option est active) | J |
| Ouvrir les plans épinglés (si l'option est active) | touche à gauche du 1 (², ou ` en QWERTY) ; à maintenir pour la roue |
| Prendre en main ou reposer un plan épinglé (si l'option est active) | 1 à 9 du pavé numérique ; 1 à 9 ou un clic quand les plans sont ouverts |
| Tourner le plan | R |
| Retourner le plan en miroir, de gauche à droite ou de haut en bas (créatif) | T, Maj+T |
| Annuler, rétablir (200 dernières actions : poses, suppressions, leviers et signaux ; en créatif, aussi le niveau, les améliorations et le contenu des stockages) | Ctrl+Z, Ctrl+Y ou Ctrl+Maj+Z |
| Poser un repère | M |
| Revenir où était la vue avant la dernière balise utilisée (créatif) | Retour arrière (⌫) |
| Épingler une forme du shop | clic sur la forme |
| Changer de couche (normale, câbles) | E (couche câbles débloquée en terminant le niveau 20) |
| Basculer un levier | clic sur le levier |
| Changer le signal d'un émetteur constant | clic dessus sur la couche câbles, puis choisir une valeur ou taper un code (`1`, `false`, `red`, `CuCuCuCu`…) et Entrée |
| Lecteur, filtre, afficheur | U, O, P (couche normale ou câbles) |
| Processeur virtuel, analyseur, comparateur | 5, 6, 7 sur la couche câbles (T : variante du processeur) |
| Exporter la base en image (fichier et presse-papiers) | F3 |
| Informations de débogage : un appui affiche les valeurs (nombre de ticks écoulés, fréquence des ticks, durée d'un tick, images par seconde, version), un deuxième ajoute le graphique des images par seconde sur 30 secondes, un troisième celui du temps de calcul d'un tick, chacun avec sa moyenne, un quatrième cache tout | F4 |
| Masquer ou afficher le HUD | F2 |
| Déplacer la carte plus vite | Maj (avec les touches de déplacement) |
| Recentrer la carte sur le hub | Espace |
| Zoomer, dézoomer | = (+), - |
| Pause, reprendre | K |
| Vitesse suivante (créatif) | H |
| Vitesse x0,1, x0,5, x1, x2, x4 (créatif) | F6, F7, F8, F9, F10 |
| Reculer, avancer d'un tick (créatif) | , et . |
| Reculer, avancer de 10 ticks (créatif) | [ et ] |
| Producteur de formes (créatif) | L |

En partie, garder Ctrl, Maj ou Alt enfoncée remplace l'aide en haut à gauche par les raccourcis
composés avec cette touche qui marchent à cet instant.

Ce sont les touches par défaut. Les touches simples (bâtiments, déplacement, pipette,
rotation, variante, améliorations, statistiques, collection de plans, plans épinglés, couche, repère, retour après une balise, export, compteur
d'images, vider et supprimer la sélection, sélection sur tous les calques, sélection d'une ligne entière, navigation, HUD, pause, vitesse, tick par tick) se changent
dans **Paramètres → Contrôles**. Les raccourcis Ctrl, Échap et Entrée restent fixes.

#### Visualiseur de formes

La page « Formes » du menu principal affiche une forme à partir de son code court (par
exemple `CuCuCuCu`), comme [viewer.shapez.io](https://viewer.shapez.io). On peut exporter
l'image en PNG, copier un lien de partage vers ce site, partir d'un exemple ou tirer une
forme au hasard. L'onglet « Formes découvertes » montre les formes de toutes vos parties ;
un clic en affiche une dans le visualiseur.

### 6. Lancer les tests

```sh
cargo test --workspace
```

Les tests qui lisent les assets importés (traductions du jeu d'origine, polices Noto)
sont marqués `#[ignore]` : sans import, ils seraient passés sans rien vérifier. Après
`cargo xtask import-assets --fonts`, lancez-les avec :

```sh
cargo test --workspace --lib --bins --tests -- --ignored
```

Ils échouent si un fichier manque. La CI importe les assets et les lance à chaque push.

Avant de proposer une modification, lancez aussi les mêmes vérifications que la CI :

```sh
cargo xtask lint
```

Le détail des outils, les hooks git et les conventions du projet sont dans
[`CONTRIBUTING.md`](CONTRIBUTING.md).

## Distribuer le jeu

`cargo xtask dist` compile le jeu avec le profil `dist` (release sans symboles de
débogage) et prépare un dossier prêt à archiver dans `target/packages/` :

```text
shapez-rs-0.8.0-x86_64-unknown-linux-gnu/
├── shapez-rs          (shapez-rs.exe sous Windows), assets intégrés
├── LICENSE
├── NOTICE
└── README.md
```

Les assets (textures, sons, polices, traductions) sont **intégrés à l'exécutable** par le
crate `shapez_assets` : il se lance seul, depuis n'importe quel dossier. Ils doivent donc
avoir été importés avant la compilation (`cargo xtask import-assets --fonts`), sinon une
compilation en release avertit que le binaire n'en contient aucun. Un fichier présent dans
`assets/` à côté de l'exécutable (ou dans `SHAPEZ_ASSETS`) passe avant la copie intégrée.
Options :

- `--target <triplet>` : compile pour une autre cible (par exemple
  `x86_64-pc-windows-gnu`, voir la section suivante) ;
- `--music` : copie aussi la musique dans `assets/sounds/music/`, si elle a été importée.
  Elle n'est jamais intégrée à l'exécutable (environ 185 Mo) et elle est exclue par
  défaut, car ses droits restent à vérifier avant une diffusion publique (voir `NOTICE`).

Sous Linux, le binaire a besoin des bibliothèques ALSA et udev du système (`libasound2`,
`libudev1`), présentes sur la plupart des distributions de bureau.

Le workflow GitHub **Release** (`.github/workflows/release.yml`) fait la même chose pour
Linux x86_64, Windows x86_64, macOS (Apple Silicon et Intel) et le web :

- lancé à la main depuis l'onglet Actions (« Run workflow »), il produit les cinq
  archives comme artefacts du run ;
- sur un tag `v*` (`git tag v0.8.0 && git push origin v0.8.0`), il les joint en plus à
  une release GitHub **en brouillon**, à relire puis publier depuis l'onglet Releases.

### Version web

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130   # la version de wasm-bindgen dans Cargo.lock
cargo xtask web
cd target/packages/shapez-rs-0.8.0-web && python3 -m http.server 8000
```

puis ouvrir <http://localhost:8000>. Le dossier contient `index.html`, `favicon.png`, `shapez.js`,
`shapez_bg.wasm` (environ 50 Mo) et `assets/`. N'importe quel hébergement statique convient
(GitHub Pages, par exemple), mais pas l'ouverture directe du fichier : le jeu télécharge
ses assets par HTTP.

Différences avec la version de bureau :

- la langue par défaut est celle du navigateur ;
- les paramètres et les sauvegardes sont dans le `localStorage` du navigateur, propre au
  site, et limité à environ 5 Mo : une très grande usine peut ne plus pouvoir être
  sauvegardée (l'erreur s'affiche alors en jeu) ;
- les navigateurs n'autorisent le son qu'après une première interaction avec la page ;
- l'export de la base (F3) est téléchargé par le navigateur, sans copie dans le
  presse-papiers ;
- le retour en arrière du mode créatif ralentit les grandes usines (voir
  [Modes de jeu](#modes-de-jeu)) ;
- le rendu passe par WebGL 2 : il est nettement plus lent que la version de bureau.

Le workflow **Release** produit aussi cette archive (`shapez-rs-<version>-web.zip`), et la
CI vérifie à chaque PR que le jeu compile pour `wasm32-unknown-unknown`.

### Mesurer les performances

```sh
cargo bench -p shapez_sim
```

Ces benchmarks mesurent un tick complet de la simulation sur des usines de 10 000 et
100 000 tuiles. Avec `SHAPEZ_BENCH_FULL=1`, la taille de 500 000 tuiles,
l'objectif du plan, s'ajoute ; sa préparation est plus longue.

- `rings` : des anneaux fermés dont tous les items tournent ;
- `blocked` : des lignes saturées dont plus rien ne bouge ;
- `factory` : des chaînes de production avec leurs machines, et `factory_edit` la même
  usine où l'on pose un convoyeur à chaque tick ;
- `circuits` : 10 000 portes logiques et processeurs virtuels.

La génération d'un chunk est aussi mesurée. La CI lance ces benchmarks sur `main`
uniquement.

Pour compter les allocations d'un tick sur ces mêmes usines :

```sh
cargo run --release -p shapez_sim --example alloc_profile
```

En régime établi, un tick n'alloue rien : une arène (`bumpalo`, plan §3.3) n'apporterait
rien. Le test `no_alloc` vérifie que cela reste vrai.

### Comparer l'apparence au jeu d'origine

`tools/visual-diff` joue les mêmes actions dans shapez.io et dans Shapez.rust, puis écrit un
rapport : captures côte à côte, tailles, zones cliquables, thème sombre et infobulles. Voir
[son README](tools/visual-diff/README.md).

## Compiler pour Windows depuis Linux

On peut produire un `.exe` Windows depuis Linux avec la cible GNU et MinGW. Exemple sous
Debian ou Ubuntu :

```sh
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu      # à lancer dans le dépôt : ajoute la cible à la toolchain 1.97.1
cargo build --release --target x86_64-pc-windows-gnu -p shapez_game
```

Le binaire est dans `target/x86_64-pc-windows-gnu/release/shapez_game.exe`. Il ne dépend
que de DLL fournies par Windows : aucune DLL MinGW n'est à copier avec lui.

Si les assets ont été importés avant la compilation, ils sont intégrés au `.exe` : il
suffit de copier ce seul fichier sur le PC Windows. `cargo xtask dist --target
x86_64-pc-windows-gnu` prépare aussi l'archive complète (licences, README).

N'utilisez pas `--features dev` pour une compilation croisée : le binaire dépendrait de
DLL qui ne sont pas distribuées avec lui.

## Variables d'environnement

Toutes sont facultatives.

| Variable | Utilisée par | Effet | Valeur par défaut |
|---|---|---|---|
| `SHAPEZ_JS_ROOT` | `cargo xtask import-assets`, oracle JS | Chemin du clone du code source de shapez.io | `../shapez.io` |
| `SHAPEZ_ASSETS` | le jeu | Dossier des assets importés ; un fichier absent y est pris dans la copie intégrée à l'exécutable | `assets/` à côté de l'exécutable s'il existe, sinon à la racine de ce dépôt |
| `SHAPEZ_EMBED_ASSETS` | la compilation | `0` : n'intègre pas les assets à l'exécutable (compilation plus rapide, le jeu lit alors `assets/` sur disque) | intégrés |
| `SHAPEZ_BUILD_COMMIT` | la compilation | Commit affiché sous le compteur d'images par seconde (F4), quand la compilation se fait hors d'un dépôt git | `git rev-parse --short=8 HEAD`, sinon `unknown` |
| `SHAPEZ_SAVE_DIR` | le jeu | Dossier des sauvegardes | voir [Sauvegardes](#sauvegardes) |
| `SHAPEZ_SANDBOX` | le jeu | Si elle est définie (par exemple `SHAPEZ_SANDBOX=1`), pour le développement, les nouvelles parties démarrent avec tous les bâtiments et variantes débloqués, et 1 000 000 formes de plan en stock pour tester le copier-coller | désactivé |
| `SHAPEZ_STRESS` | le jeu | Nombre de tuiles d'une usine de charge ajoutée aux nouvelles parties : des anneaux de convoyeurs chargés d'items, à droite du hub. Le temps d'image s'affiche alors dans les logs, pour profiler le rendu | désactivé |
| `SHAPEZ_SETTINGS` | le jeu | Fichier des paramètres | voir [Paramètres](#paramètres) |
| `SHAPEZ_SCREENSHOT_DIR` | le jeu | Dossier des exports de la base (F3) | voir [Paramètres](#paramètres) |
| `SHAPEZ_LANG` | le jeu | Langue de l'interface : `fr`, `de`, `pt-BR`… (identifiants du jeu d'origine, ou code de langue comme `fr_FR`). Elle passe avant la langue choisie dans les [paramètres](#paramètres), qui passe elle-même avant la langue du système (`LC_ALL`, `LC_MESSAGES`, `LANG`). Le chinois, le japonais, le coréen, le russe, l'ukrainien et l'hébreu demandent les polices Noto importées par `cargo xtask import-assets --fonts` ; sans elles, ces langues retombent sur l'anglais | langue du système, sinon anglais |
| `SHAPEZ_SEED` | le jeu | Graine des nouvelles parties, de 0 à 100 000, quand le champ « Seed » est laissé vide, pour obtenir toujours la même carte | aléatoire |
| `SHAPEZ_CAPTURE` | le jeu, compilé avec `--features capture` | Taille de la fenêtre (`1920x1080`) ; le jeu obéit alors aux commandes de [`tools/visual-diff`](tools/visual-diff/README.md) | désactivé |
| `SHAPEZ_GOLDEN_SHAPES`, `SHAPEZ_GOLDEN_BELTS`, `SHAPEZ_GOLDEN_WIRES` | tests | Fichier de vecteurs de test plus grand à vérifier (voir [Oracle JS](#oracle-js)) | fichiers de `tests/golden/` |

Sous Linux et macOS, on définit une variable pour une seule commande en la plaçant
devant : `SHAPEZ_SEED=1234 cargo run`. Sous Windows (PowerShell), on la définit pour la
session du terminal : `$env:SHAPEZ_SEED = "1234"`, puis `cargo run`.

## Sauvegardes

Les parties sont sauvegardées automatiquement toutes les 2 minutes (l'intervalle se règle
dans les paramètres) et en quittant ; la sauvegarde automatique se prépare en arrière-plan. Le
menu principal liste les sauvegardes existantes, avec leur seed ; le menu pause montre celle
de la partie en cours. Un clic sur la seed la copie. Les sauvegardes sont rangées dans le
dossier de données de la plateforme, ou dans `SHAPEZ_SAVE_DIR` s'il est défini :

| Plateforme | Dossier |
|---|---|
| Linux | `~/.local/share/shapez-rs/saves` |
| macOS | `~/Library/Application Support/shapez-rs/saves` |
| Windows | `%APPDATA%\shapez-rs\data\saves` |

### Collection de plans

L'option « Collection de plans » garde des plans d'une partie à l'autre, dans le fichier
`blueprints.json` du dossier ci-dessus. L'idée vient du mod
[« Blueprint Book »](https://mod.io/g/shapez/m/blueprint-book). La collection s'ouvre par le
bouton de la barre en haut à droite, la touche J, ou le bouton du menu principal, au-dessus
des sauvegardes.

- **Enregistrer** y ajoute le plan en main, les bâtiments sélectionnés ou le bâtiment en
  main, sinon le dernier plan copié. On lui donne un nom et des tags, que le crayon permet de
  changer.
- La recherche porte sur les noms et les tags, sans tenir compte des majuscules ni des
  accents. Un clic sur un tag ne montre que les plans qui le portent.
- **Utiliser** prend le plan en main, comme un plan collé : il faut avoir débloqué les plans
  et tous ses bâtiments, et sa pose coûte le même prix.
- **Copier** met le plan dans le presse-papiers sous forme de chaîne de caractères
  (`>>>…<<<`), et **Importer** lit une telle chaîne. Le format est celui du mod
  [« Blueprint Strings »](https://mod.io/g/shapez/m/blueprint-strings) 1.10.0, d'après son
  code. Les chaînes de ses versions précédentes se lisent aussi. Un plan qui contient un
  bâtiment ajouté par un mod est refusé.

L'option « Accès aux plans épinglés » ajoute une punaise à chaque plan de la collection et
choisit où les plans épinglés, neuf au plus, apparaissent en partie :

- **Barre à deux pages** : une case au bout de la barre des bâtiments la remplace par les
  plans ; « Bâtiments », ou prendre un bâtiment en main, la ramène.
- **Roue autour du curseur** : rien à l'écran tant que la touche n'est pas maintenue. La
  direction du curseur choisit un plan, et relâcher la touche le prend.
- **Tiroir à droite** : une languette sous la liste des balises, qui s'ouvre au survol ou avec
  la touche. Elle descend quand la liste des balises s'allonge ou qu'un panneau s'affiche
  au-dessus.
- **Case dans la barre** : une case au bout de la barre ouvre les neuf plans juste au-dessus.

Une même touche ouvre les quatre, à gauche du 1 par défaut. Un clic ou les chiffres 1 à 9
prennent alors un plan en main ; le pavé numérique le fait sans rien ouvrir. Prendre le plan
déjà en main le repose. Un plan épinglé prend la première place libre et la garde ; les
épingles sont communes à toutes les sauvegardes. Un plan pas encore débloqué est pâle.

### Importer et exporter

Le bouton **Importer** du menu principal ouvre le sélecteur de fichiers du système. Il
accepte :

- une sauvegarde de Shapez.rust (`.shapezsave`) : elle est vérifiée (signature, somme de
  contrôle, contenu) puis copiée dans le dossier des sauvegardes ;
- une sauvegarde du **jeu d'origine** (`.bin`, exportée depuis shapez 1 ou copiée depuis
  son dossier de sauvegardes) : elle est décodée, vérifiée puis convertie. Sont repris
  les bâtiments (avec le signal des émetteurs constants, l'état des leviers et le contenu
  des stockages), le niveau, les améliorations, le stock du hub, les repères et les
  formes épinglées. Une partie qui contient des producteurs de formes (mod « Item
  Producer ») passe en mode créatif. Les items en transit, les statistiques et ce qui vient de mods ne le
  sont pas : le dialogue de fin d'import liste ce qui a été laissé de côté.

Un fichier abîmé, modifié ou d'un format inconnu est refusé avec un message, sans rien
écrire. Les sauvegardes antérieures au format 1006 du jeu d'origine (très anciennes versions)
doivent d'abord être ouvertes puis réexportées depuis shapez.

L'icône d'export d'une sauvegarde demande le format, **Shapez.rust** (`.shapezsave`) ou
**jeu d'origine** (`.bin`, lisible par l'import de shapez 1.5), puis où enregistrer le
fichier. La conversion se fait aussi en ligne de commande :

```sh
cargo run --release -p shapez_save --example convert -- partie.bin partie.shapezsave
cargo run --release -p shapez_save --example convert -- --bin partie.shapezsave partie.bin
```

## Paramètres

Le bouton « Paramètres » du menu principal règle la langue, le volume des effets, celui
de la musique, le plein écran, le thème (sombre, clair, OLED ou celui du système) et l'aide
daltonien. Tout s'applique tout de suite, sauf la langue, qui s'applique au prochain
lancement. Les effets sonores viennent de `cargo xtask import-assets` ; la musique n'est
jouée que si elle a été importée avec `--music`.

Avec « Thème du système », le jeu passe en clair ou en sombre avec le système, même en
cours de partie. Sous Linux, il lit la préférence du bureau par le portail XDG, avec
`dbus-send` ; si le système n'indique rien, le dernier thème utilisé reste en place.

Le thème « OLED (noir pur) » met les fonds en noir pur, donc éteints sur un écran OLED, et
atténue les textes fixes pour ménager la dalle. « Thème du système » ne le choisit jamais :
il se sélectionne à la main.

Le thème change les couleurs de la carte en partie (fond, grille, gisements), du texte posé
dessus et des menus. L'aide daltonien affiche le nom de la couleur sous le curseur (item
d'un convoyeur, item en sortie d'un bâtiment, ou gisement) et entoure la tuile, comme dans
le jeu d'origine.

« Afficheurs sur le calque de câblage » (catégorie « Interface utilisateur », désactivé
par défaut) montre la valeur des afficheurs par-dessus le voile vert, les
câbles et les connecteurs de ce calque. L'option reprend le mod
[« Displays on Wire Layer »](https://mod.io/g/shapez/m/displays-on-wire-layer) de nabbydude.

« Chiffres du niveau des améliorations » (catégorie « Interface utilisateur ») écrit ce
niveau en chiffres romains (I, II, III), comme le jeu d'origine et par défaut, ou en
chiffres arabes (1, 2, 3).

« Poubelles toujours à l'endroit » (catégorie « Interface utilisateur », désactivé par
défaut) affiche les poubelles droites, quelle que soit l'orientation choisie à la pose : sur
la carte, dans l'aperçu de placement, dans les plans et dans la vue carte. Seul l'affichage
change : chaque poubelle garde son orientation dans la sauvegarde. L'option reprend le mod
[« Trash Fixer »](https://skimnerphi.net/mods/trash_fixer/) de dengr1065.

« Collection de plans » (catégorie « Interface utilisateur », désactivé par défaut) ajoute la
[collection de plans](#collection-de-plans). « Accès aux plans épinglés », désactivé par
défaut aussi, garde jusqu'à neuf plans à portée, avec quatre interfaces au choix ; il lui faut
la collection.

« Formes récentes des signaux constants » (catégorie « Interface utilisateur », désactivé par
défaut) propose les dernières formes choisies quand on règle un signal constant ou qu'on
remplit un stockage vide. Les objets toujours proposés (0, 1, couleurs, forme des plans) ne
sont pas retenus. Deux réglages la complètent : le nombre de formes affichées, de 1 à
30 (15 par défaut), et leur place, en tête de la grille ou à part. La liste est commune à
toutes les sauvegardes, dans le fichier `recent-codes.json` de leur
[dossier](#sauvegardes) ; elle ne se remplit que si l'option est activée. L'option reprend le
mod [« Recent Codes »](https://skimnerphi.net/mods/recent_codes/) de dengr1065.

Deux curseurs de la catégorie « Avancé » règlent la caméra :

- « Seuil de la vue carte », de 20 à 100 % (90 % par défaut) : zoom en dessous duquel la vue
  carte remplace la vue normale. Une valeur basse garde plus longtemps les bâtiments et les
  items visibles, mais demande plus de ressources ;
- « Dézoom maximal », de 1 à 50 % (10 % par défaut, comme le jeu d'origine) : jusqu'où la
  caméra peut s'éloigner.

« Pipette et suppression sur le calque de câblage » (catégorie « Avancé », désactivé par
défaut) permet de reprendre et de supprimer, depuis ce calque, les lecteurs de débit,
interrupteurs, filtres et afficheurs. Un câble posé au même endroit passe d'abord : il faut
un second appui pour atteindre le bâtiment dessous. Ces bâtiments restent aussi en main quand
on change de calque. L'option reprend le mod
[« Pipette and Delete on Wires Layer »](https://mod.io/g/shapez/m/pipette-and-delete-on-wires-layer)
de nabbydude.

En partie, **F3** exporte toute la base en PNG, comme le jeu d'origine : après un
avertissement, l'image, qui couvre tous les bâtiments (128 pixels par chunk, moins pour une
très grande base), est copiée dans le presse-papiers (sauf dans la version web) et écrite
dans le dossier `screenshots` du dossier de données (à côté des sauvegardes), ou dans
celui indiqué par `SHAPEZ_SCREENSHOT_DIR`.

L'écran **Contrôles** liste les touches par catégorie, comme le jeu d'origine : « Changer »
attend la nouvelle touche (Échap annule), « Réinitialiser » revient à la touche par défaut.
Les touches sont physiques : celle à la place du W d'un clavier QWERTY reste « aller en
haut » sur un AZERTY. Leur libellé suit l'agencement du clavier dès qu'elles ont été
tapées une fois ; avant, c'est le nom QWERTY. Seules les touches changées sont
enregistrées, sous `keybindings`.

Les paramètres sont enregistrés à chaque changement dans `settings.json`, dans le dossier
de configuration de la plateforme, ou dans le fichier indiqué par `SHAPEZ_SETTINGS` :

| Plateforme | Fichier |
|---|---|
| Linux | `~/.config/shapez-rs/settings.json` |
| macOS | `~/Library/Application Support/shapez-rs/settings.json` |
| Windows | `%APPDATA%\shapez-rs\config\settings.json` |

Pour garder, partager ou reprendre une configuration sur un autre ordinateur, les boutons
**Importer** et **Exporter** sont en haut à droite de deux écrans, chacun avec son fichier :

| Écran | Fichier proposé | Contenu |
|---|---|---|
| Paramètres | `shapez-rust-settings.json` | tous les paramètres, sauf les touches |
| Contrôles | `shapez-rust-keybindings.json` | la touche de chaque action |

Un import s'applique tout de suite et ne touche pas à ce que contient l'autre fichier. Une
entrée absente garde sa valeur actuelle ; une entrée inconnue ou invalide est ignorée et
signalée. `settings.json`, le fichier du jeu, n'est pas un fichier d'import.

## Organisation du code

| Crate | Rôle | Dépend de Bevy |
|---|---|---|
| `crates/shapez_core` | Grille, formes (codes courts, opérations), couleurs, items, registre | non |
| `crates/shapez_render_shapes` | Rastérisation des formes en RGBA (tiny-skia) | non |
| `crates/shapez_sim` | Simulation déterministe à 60 ticks/s, en entiers ; génération de carte identique au JS | non |
| `crates/shapez_save` | Sauvegardes : en-tête, état JSON compressé zstd, CRC32, migrations, dossier ; collection de plans et ses chaînes | non |
| `crates/shapez_assets` | Assets importés, intégrés à l'exécutable à la compilation | non |
| `crates/shapez_game` | Binaire Bevy : rendu, entrées, UI, autosave | oui |
| `xtask` | Tâches de développement : `import-assets` (assets du jeu d'origine), `dist` (archive du jeu), `web` (version web), `lint` et `install-hooks` (vérifications, voir [`CONTRIBUTING.md`](CONTRIBUTING.md)) | non |

Le plan prévoyait aussi une crate `shapez_data` pour décrire bâtiments, niveaux et
améliorations dans des fichiers de données. Elle n'a pas été créée : ces définitions
sont écrites en Rust dans `shapez_sim` (`building.rs`, `hub_goals.rs`, `upgrades.rs`,
`unlocks.rs`), au plus près du code JS qu'elles reprennent.

Les benchmarks de la simulation sont dans `crates/shapez_sim/benches`, les scripts de
l'[oracle JS](#oracle-js) dans `tools/js-oracle`, la
[comparaison visuelle](tools/visual-diff/README.md) dans `tools/visual-diff`, les logos et
la préparation du fond du menu dans `branding/` et la page de la version web dans `web/`.

### Modules de `shapez_game`

Le crate du jeu est rangé par domaine. Tous les modules sont `pub(crate)` sauf `files`,
utilisé par `main.rs` ; le compilateur signale donc le code devenu inutile.

| Dossier | Contenu |
|---|---|
| `render/` | Carte par chunk, bâtiments, items, textures des formes, dessins au-dessus et en dessous des bâtiments, silhouettes de la vue d'ensemble, vignette, export de la base en image |
| `screens/` | Écrans plein écran : menu principal, pause, options, contrôles, à propos, historique, mods, visualiseur de formes |
| `hud/` | Interface en partie : barre des bâtiments, améliorations, statistiques, balises, informations du bâtiment, fin de niveau, notifications, dialogues (couches, émetteur constant), collection de plans, mode créatif, tutoriel, couche des câbles, compteur d'images |
| `input/` | Caméra, placement des bâtiments, édition de masse (sélection, copier-coller, annuler), touches réassignables |
| `persistence/` | Sauvegardes (autosave, import et export) et paramètres (import et export compris) |
| racine | Pont avec la simulation (`sim.rs`), états de l'application, traductions, audio, thèmes, composants d'interface communs (`ui_kit/`), lecture des assets au démarrage |

### Nom du projet

Le projet s'appelle **Shapez.rust** partout où un joueur ou un lecteur le voit : titre de
la fenêtre et de la page web, menu principal, documentation. L'identifiant technique
`shapez-rs` reste celui des dossiers de sauvegardes et de paramètres, des archives
produites par `cargo xtask dist` et `cargo xtask web`, et du préfixe des clés de
stockage de la version web : le changer ferait perdre leurs sauvegardes aux joueurs
existants. Le binaire Cargo s'appelle `shapez_game`, comme sa crate.

## Oracle JS

Le code JavaScript d'origine sert de spécification. Les scripts de `tools/js-oracle/`
l'exécutent dans Node (sans webpack) pour produire des vecteurs de test, qui sont
versionnés dans le dépôt. Seules les personnes qui régénèrent ces vecteurs ont besoin de
Node et du clone de shapez.io ; la CI n'en a pas besoin. Le code JS est cherché dans
`../shapez.io/src/js`, ou dans `$SHAPEZ_JS_ROOT/src/js`.

Régénérer les vecteurs versionnés :

```sh
node tools/js-oracle/shapes.mjs > crates/shapez_core/tests/golden/shapes.json            # 2 000 cas
node tools/js-oracle/rng.mjs > crates/shapez_core/tests/golden/alea.json
node tools/js-oracle/map.mjs > crates/shapez_sim/tests/golden/map.json                   # chunks (-15..15)², 3 graines
node tools/js-oracle/belts.mjs > crates/shapez_sim/tests/golden/belts.json               # 100 chemins de convoyeurs
node tools/js-oracle/progression.mjs > crates/shapez_sim/tests/golden/progression.json   # paliers et freeplay
node tools/js-oracle/wires.mjs 80 > crates/shapez_sim/tests/golden/wires.json             # 80 circuits de câbles et processeurs virtuels
```

Vérifier un jeu de cas plus grand, sans le versionner :

```sh
node tools/js-oracle/shapes.mjs 10000 > /tmp/shapes.json
SHAPEZ_GOLDEN_SHAPES=/tmp/shapes.json cargo test -p shapez_core --test golden_shapes
node tools/js-oracle/belts.mjs 1500 > /tmp/belts.json
SHAPEZ_GOLDEN_BELTS=/tmp/belts.json cargo test -p shapez_sim --test golden_belts
```

## Licence

GPL-3.0-or-later, comme le jeu d'origine. Voir [`NOTICE`](NOTICE) et [`LICENSE`](LICENSE).
Le logo (dossier [`branding/`](branding/README.md)) est l'icône du jeu d'origine, dont le
gris est remplacé par l'orange de Rust.
« shapez » est une marque de tobspr Games ; ce projet n'est ni affilié ni approuvé par
tobspr Games.
