# Comparaison visuelle avec le jeu d'origine

Cet outil lance [shapez.io](https://github.com/tobspr-games/shapez.io) et Shapez.rust, leur
fait jouer les mêmes actions, et écrit un rapport de leurs différences. Il ne corrige rien.

Les captures du jeu d'origine sont refaites à chaque passage et restent dans `target/` :
aucune n'est versionnée.

## Lancer

Il faut :

- un clone git de shapez.io (`../shapez.io`, ou la variable `SHAPEZ_JS_ROOT`) ;
- les assets du jeu, polices Noto comprises : `cargo xtask import-assets --fonts` ;
- Node.js 20 ou plus récent, et Yarn ;
- un pilote Vulkan. Sans carte graphique, `mesa-vulkan-drivers` suffit ; sans écran, il
  faut aussi `xvfb`.

```sh
cd tools/visual-diff
npm install
npx playwright install chromium
npm start
```

Le premier passage compile les deux jeux. La comparaison complète prend ensuite une douzaine
de minutes sur quatre cœurs sans carte graphique. Le jeu d'origine est compilé dans une copie, en
version Steam : votre clone n'est pas modifié.

Le rapport est dans `target/visual-diff/report/` : `rapport.html` se lit seul dans un
navigateur, `rapport.json` contient les mêmes résultats pour un script.

| Option | Effet |
| --- | --- |
| `--only <contrôle>` | Un seul contrôle : `views`, `theme`, `clicks`, `map` ou `hover`. Répétable |
| `--views <ids>` | Certains écrans : `menu`, `options`, `controles`, `mods`, `a-propos`, `debut`, `tuto-extracteur`, `tuto-convoyeur`, `tuto-poubelle`, `tuto-carres`, `tuto-video`, `usine`, `usine-proche`, `vue-carte`, `pose`, `pause` |
| `--sizes <tailles>` | Certaines tailles de fenêtre : `1920x1080`, `1280x720`, `3440x1440`, `1000x900` |
| `--executable <chemin>` | Shapez.rust déjà compilé avec `--features capture` |

Par exemple, après une retouche du menu :
`npm start -- --only views --views menu --sizes 1920x1080`.

`CHROMIUM` donne le chemin d'un Chromium déjà installé.

## Ce qui est vérifié

| Contrôle | Question posée |
| --- | --- |
| `views` | Les écrans se ressemblent-ils, en clair, en sombre et à quatre tailles de fenêtre ? Les boutons ont-ils la même taille, la même place et la même surface sensible ? |
| `theme` | Après un changement de thème en cours de route, l'écran est-il le même qu'après un lancement dans ce thème ? |
| `clicks` | Chaque bouton présent dans les deux jeux réagit-il au clic dans les deux ? |
| `map` | Où peut-on poser un bâtiment, et déplacer la carte ? Un point tous les 20 pixels |
| `hover` | Que change le survol des bâtiments et des boutons, avec et sans Alt ? |

Le rapport sépare le fonctionnement (zones, clics, survols, thème, tailles) de l'apparence
(captures).

## Comment ça marche

- **Même scène.** Le code du jeu d'origine construit les usines de `scenes.mjs`, puis les
  exporte en `.bin`. Shapez.rust ouvre ce fichier.
- **Même instant.** Le temps n'avance que sur demande, un tick par image. Dans la page,
  `performance.now` et `requestAnimationFrame` sont remplacés ; dans Shapez.rust, c'est le
  rôle de `crates/shapez_game/src/capture.rs`, compilé seulement avec la feature `capture`.
- **Même souris.** Les clics, les touches et les survols passent par le chemin habituel
  des événements de chaque jeu.
- **Comparaison tolérante.** Un pixel compte comme différent si aucun pixel de couleur
  proche (distance OKLab de 6 sur 100) n'existe à moins de 2 pixels dans l'autre image. Le
  lissage du texte ne compte donc pas.

## Limites

- Les écarts voulus du menu (`MENU_GAPS` dans `checks.mjs` : bannières, liens, vidéo de
  fond, logo) sont retirés de la comparaison et montrés à part.
- Les animations de l'interface sont comparées une fois finies.
- Le rendu logiciel d'une machine sans carte graphique peut différer un peu du vôtre.
- Le son, le web et les réglages de simplification ne sont pas couverts.

## Tests de l'outil

```sh
npm test
```
