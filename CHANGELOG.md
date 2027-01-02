# Historique des versions

Ce fichier est la seule source de l'historique : le jeu l'intègre à la compilation et
l'affiche dans son écran « Historique ». Son format est décrit dans
[`CONTRIBUTING.md`](CONTRIBUTING.md#historique-des-versions). Les versions suivent
[SemVer](https://semver.org/lang/fr/).

## Non publié

### Ajouts

- Option « Collection de plans » : une collection commune à toutes les sauvegardes, avec des
  tags, une recherche et des aperçus. Elle s'ouvre depuis la barre en haut à droite, avec J ou
  depuis le menu principal. Ses plans se copient et s'importent en chaînes de caractères, au
  format du mod « Blueprint Strings ». Idée reprise du mod « Blueprint Book » (#185).
- Option « Accès aux plans épinglés » : jusqu'à neuf plans de la collection à portée, avec
  quatre interfaces au choix : une seconde page de la barre des bâtiments, une roue autour du
  curseur, un tiroir à droite ou une case dans la barre. La touche à gauche du 1 les ouvre, et
  le pavé numérique prend un plan directement ; les touches se changent dans les contrôles
  (#195).
- Garder Ctrl, Maj ou Alt enfoncée montre, dans l'aide en haut à gauche, les raccourcis
  composés avec cette touche qui marchent à cet instant (#189).
- Barre de recherche dans les options, toutes catégories confondues, et dans la liste des
  touches, où l'on cherche une action, une touche ou une catégorie (#192).
- Option « Formes récentes des signaux constants » : le dialogue d'un signal constant ou d'un
  stockage vide propose les dernières formes choisies, communes à toutes les sauvegardes. Leur
  nombre et leur place se règlent. Repris du mod « Recent Codes » (#190).
- Les graphiques de F4 affichent la moyenne des 30 dernières secondes : images par seconde et
  temps de calcul d'un tick (#201).

### Corrections

- Taper dans un champ de texte en pleine partie ne met plus la partie en pause et ne change
  plus sa vitesse (#185).
- L'écran « À propos » sépare Shapez.rust, projet de fans non officiel, du jeu d'origine et de
  ses auteurs. Ses liens, en bleu, s'ouvrent dans le navigateur (#197).
- Chaque image demande nettement moins de calcul au processeur et de dessin à la carte
  graphique (#199).
- Cliquer sur un bouton de l'interface avec un plan en main ne pose plus le plan sur la carte,
  derrière le bouton (#195).

<details>
<summary>English</summary>

### Added

- “Blueprint library” option: a library shared by all savegames, with tags, search and
  previews. Open it from the bar in the top right corner, with J or from the main menu. Its
  blueprints can be copied and imported as strings, in the format of the “Blueprint Strings”
  mod. Idea taken from the “Blueprint Book” mod (#185).
- “Pinned blueprints” option: up to nine blueprints from the library within reach, with four
  interfaces to choose from: a second page of the building toolbar, a wheel around the cursor,
  a drawer on the right or a slot in the toolbar. The key left of 1 opens them, and the numeric
  keypad takes a blueprint directly; the keys can be changed in the keybindings (#195).
- Holding Ctrl, Shift or Alt shows, in the hints in the top left corner, the shortcuts that
  combine with that key and work at that moment (#189).
- Search bar in the settings, across all categories, and in the keybindings list, where you can
  search for an action, a key or a category (#192).
- “Recent constant signal shapes” option: the dialog of a constant signal or an empty storage
  offers the last shapes you chose, shared by all savegames. Their number and position can be
  set. Taken from the “Recent Codes” mod (#190).
- The F4 graphs show the average over the last 30 seconds: FPS and tick computation time
  (#201).

### Fixed

- Typing in a text field during a game no longer pauses it or changes its speed (#185).
- The “About” screen separates Shapez.rust, an unofficial fan project, from the original game
  and its authors. Its links, in blue, open in the browser (#197).
- Each frame takes much less processor time and graphics card work (#199).
- Clicking an interface button with a blueprint in hand no longer places the blueprint on the
  map behind the button (#195).

</details>

## 0.8.0

### Ajouts

- Thème « OLED (noir pur) », à choisir dans les options : fonds noirs, donc éteints sur un
  écran OLED, et textes fixes atténués pour ménager la dalle (#140).
- Option « Poubelles toujours à l'endroit » : les poubelles s'affichent droites, quelle que
  soit l'orientation choisie à la pose. Reprise du mod « Trash Fixer » (#143).
- La seed de chaque sauvegarde s'affiche dans le menu principal, et celle de la partie en
  cours dans le menu pause ; un clic la copie (#142).
- Les variantes du bâtiment en main s'affichent sous son panneau d'information ; un clic ou
  la touche T en choisit une, et la dernière choisie est retenue pour chaque bâtiment (#153).
- Créatif : avec un plan en main, T le retourne de gauche à droite et Maj+T de haut en bas.
  Repris du mod « Reflection » (#149).
- Alt + clic sélectionne un convoyeur entier, ou un câble entier sur la couche des câbles,
  tunnels compris ; avec Maj, il s'ajoute à la sélection. La touche se change dans les
  contrôles (#146).
- Import et export de la configuration dans un fichier : les paramètres généraux depuis les
  options, les touches depuis les contrôles, chacun avec son propre fichier (#150).
- Créatif : la touche Retour arrière ramène la vue où elle était avant la dernière balise
  utilisée ; elle se change dans les contrôles (#147).
- Créatif : N inverse la couleur des câbles de la sélection ; la touche est réglable (#148).
- Option « Dézoom maximal » : un curseur choisit jusqu'où la caméra peut s'éloigner, de 1 %
  (dix fois plus loin que le jeu d'origine) à 50 % (#165, #170).
- Le seuil de la vue carte se règle avec un curseur, de 20 à 100 % (#170).
- F4 montre aussi des graphiques des 30 dernières secondes : un deuxième appui ajoute celui
  des images par seconde, un troisième celui du temps de calcul d'un tick, et un quatrième
  cache tout (#162).
- La capture de toute la base (F3) est aussi copiée dans le presse-papiers, et demande
  confirmation comme dans le jeu d'origine (#160).
- Créatif : un curseur des paramètres de performance règle combien de ticks on peut remonter,
  de 1 à 60. Moins de ticks rendent chaque retour plus rapide dans une grande usine (#164).
- Créatif : quand le retour en arrière est désactivé dans les paramètres, les boutons « -10 »
  et « -1 » disparaissent de la barre du temps (#175).

### Corrections

- Le passage important de la description d'un bâtiment ressort de nouveau en blanc (#153).
- Prendre un bâtiment en main lâche le plan en cours de pose (#153).
- Les grandes usines ne s'arrêtent plus un instant à chaque sauvegarde, préparée en
  arrière-plan, ni en mode créatif pour garder les derniers ticks (#168).
- Créatif : garder les derniers ticks pour revenir en arrière ne ralentit plus la partie, sauf
  dans la version web (#180).
- La vue carte reste fluide au grand dézoom et ne fige plus le jeu quand on y passe : la
  carte se remplit du centre vers les bords (#171).
- La capture de la base est plus nette, garde sa pleine taille pour les grandes bases, et ne
  montre plus ni les items des convoyeurs, ni les câbles, ni le bâtiment en main (#160).

<details>
<summary>English</summary>

### Added

- “OLED (pure black)” theme, available in the settings: black backgrounds, so switched off on
  an OLED screen, and dimmed static text to spare the panel (#140).
- “Trash always upright” option: trash is shown upright, whichever way it was turned when
  placed. Taken from the “Trash Fixer” mod (#143).
- The seed of each savegame is shown in the main menu, and the seed of the current game in the
  pause menu; click it to copy it (#142).
- The variants of the building in hand are shown below its info panel; click one or press T to
  choose it, and the last choice is remembered for each building (#153).
- Creative: with a blueprint in hand, T mirrors it left to right and Shift+T top to bottom.
  Taken from the “Reflection” mod (#149).
- Alt + click selects a whole belt, or a whole wire on the wires layer, including tunnels; with
  Shift, it is added to the selection. The key can be changed in the keybindings (#146).
- Import and export of the configuration as a file: general settings from the settings screen,
  keybindings from the keybindings screen, each with its own file (#150).
- Creative: Backspace brings the view back to where it was before the last marker used; the
  key can be changed in the controls (#147).
- Creative: N inverts the color of the selected wires; the key can be changed (#148).
- “Maximum zoom out” option: a slider sets how far out the camera can go, from 1% (ten times
  as far as the original game) to 50% (#165, #170).
- The map view threshold is set with a slider, from 20 to 100% (#170).
- F4 also shows graphs of the last 30 seconds: a second press adds the FPS graph, a third
  one the tick computation time graph, and a fourth one hides everything (#162).
- The screenshot of the whole base (F3) is also copied to the clipboard, and asks for
  confirmation like the original game (#160).
- Creative: a slider in the performance settings sets how many ticks you can step back, from
  1 to 60. Fewer ticks make each step back faster in a large factory (#164).
- Creative: when stepping back is turned off in the settings, the “-10” and “-1” buttons
  disappear from the time bar (#175).

### Fixed

- The important part of a building's description stands out in white again (#153).
- Taking a building in hand drops the blueprint being placed (#153).
- Large factories no longer freeze for a moment at each save, now prepared in the
  background, nor in creative mode to keep the last ticks (#168).
- Creative: keeping the last ticks to step back no longer slows the game down, except in the
  web version (#180).
- The map overview stays smooth when zoomed far out, and no longer freezes the game when
  opening it: the map fills in from the centre (#171).
- The base screenshot is sharper, keeps its full size for large bases, and no longer shows
  items on belts, wires or the building in hand (#160).

</details>

## 0.7.0 – 2026-12-27

### Ajouts

- Modes de jeu « Survie » et « Créatif », choisis à la création d'une partie et gardés dans
  sa sauvegarde (#125).
- Création d'une partie : seed au choix et carte avec ou sans gisements (#125).
- Créatif : tous les bâtiments, la couche des câbles et le copier-coller disponibles dès le
  début ; les plans sont gratuits (#125).
- Créatif : boutons - et + pour le niveau du hub (#125).
- Créatif : boutons --, -, + et ++ pour les paliers d'amélioration, de 1 ou de 10, par
  catégorie ou toutes à la fois ; passage au maximum et remise à zéro (#125).
- Créatif : Ctrl+Z et Ctrl+Y annulent et rétablissent aussi le niveau, les paliers
  d'amélioration et le contenu des stockages remplis ou vidés à la main (#132).
- Créatif : pas de tutoriel ni d'astuces de début de partie (#125).
- Créatif : producteur de formes, et boutons pour remplir ou vider un stockage (#125).
- Créatif : vitesses x0,1 et x0,5 en plus, avance tick par tick et retour jusqu'à 60 ticks
  en arrière, désactivable dans les paramètres ; chaque action a sa touche, réglable (#125).
- Informations de débogage (F4) : nombre de ticks écoulés (#125).
- Option « Chiffres du niveau des améliorations » : romains (I, II, III) ou arabes (1, 2, 3)
  (#129).
- La page « Formes » du menu principal devient un visualiseur, comme viewer.shapez.io : code
  court à saisir, aperçu, export en PNG, lien à partager, exemples et forme au hasard (#136).
- Page « Formes » : l'onglet « Formes découvertes » montre, à la demande, les formes de toutes
  vos parties ; un clic en affiche une dans le visualiseur (#136).

### Modifications

- Le contrôle de la vitesse (H) est réservé au mode créatif ; les parties existantes sont en
  survie (#125).

### Corrections

- Menu des améliorations : les cartes gardent leurs marges après un achat (#125).
- Le premier clic sur un bouton après la fermeture de la fenêtre qu'il avait ouverte n'est
  plus perdu (#133).
- Stockages : les couleurs s'affichent comme dans le jeu d'origine, et le gris n'est plus
  invisible (#134).

<details>
<summary>English</summary>

### Added

- "Survival" and "Creative" game modes, chosen when creating a game and kept in its save
  (#125).
- Game creation: pick the seed, and a map with or without resource patches (#125).
- Creative: every building, the wires layer and copy-paste are available from the start;
  blueprints are free (#125).
- Creative: - and + buttons for the hub level (#125).
- Creative: --, -, + and ++ buttons for the upgrade tiers, by 1 or by 10, for one category or
  all at once; max out and reset buttons (#125).
- Creative: Ctrl+Z and Ctrl+Y also undo and redo the level, the upgrade tiers and the content
  of storages filled or emptied by hand (#132).
- Creative: no tutorial and no early game hints (#125).
- Creative: item producer, and buttons to fill or empty a storage (#125).
- Creative: extra x0.1 and x0.5 speeds, tick by tick stepping and rewind of up to 60 ticks,
  which can be turned off in the settings; each action has its own rebindable key (#125).
- Debug information (F4): number of elapsed ticks (#125).
- "Upgrade tier numerals" option: Roman (I, II, III) or Arabic (1, 2, 3) (#129).
- The "Shapes" page of the main menu is now a viewer, like viewer.shapez.io: type a short key,
  preview it, export it as a PNG, share a link, try examples or a random shape (#136).
- "Shapes" page: the "Discovered shapes" tab shows, on demand, the shapes of all your games;
  click one to open it in the viewer (#136).

### Changed

- Speed control (H) is now creative only; existing games are survival games (#125).

### Fixed

- Upgrades menu: cards keep their padding after a purchase (#125).
- The first click on a button after closing the window it had opened is no longer lost
  (#133).
- Storages: colors look like in the original game, and gray is no longer invisible (#134).

</details>

## 0.6.0 – 2026-12-26

### Ajouts

- Menu principal : fond animé, badges et logo comme dans le jeu d'origine (#118).
- Tutoriel du début de partie : panneau, repères et vidéos (#105).
- Copie des plans sur les deux calques avec Alt (#116).
- Option « Pipette et suppression sur le calque de câblage » (#115).
- Option « Afficheurs sur le calque de câblage » (#108).
- Option « Tunnels automatiques » (#96).
- Thème clair ou sombre suivi automatiquement selon le système (#110).
- Groupes d'extracteurs : infobulle de débit et pourcentage d'utilisation commun (#97).
- Convoyeurs animés : les flèches défilent dans le sens des items (#95).

### Modifications

- Planificateur (Maj) et informations de débogage (F4) au style du jeu d'origine (#93, #94).
- Simulation des grandes usines nettement plus rapide (#101, #102, #103).
- L'historique du jeu liste toutes les versions, avec leur numéro.

### Corrections

- Générateur constant : un seul bâtiment posé par clic (#120).
- Annuler et rétablir rendent exactement l'état d'avant (#112).
- Valeur des afficheurs dessinée au-dessus de leur connecteur (#108).
- Aperçu du bâtiment en main : plus de hub ni de rectangle blanc furtifs (#106).
- Balises de la vue carte fixées à leur point pendant le déplacement (#99).
- La souris agit de nouveau autour des boutons de la barre du bas (#98).

<details>
<summary>English</summary>

### Added

- Main menu: animated background, badges and logo like in the original game (#118).
- Early game tutorial: panel, markers and videos (#105).
- Copying blueprints on both layers with Alt (#116).
- "Pipette and deletion on the wires layer" option (#115).
- "Displays on the wires layer" option (#108).
- "Auto tunnels" option (#96).
- Light or dark theme following the system automatically (#110).
- Extractor groups: throughput tooltip and shared usage percentage (#97).
- Animated belts: the arrows move in the direction of the items (#95).

### Changed

- Blueprint planner (Shift) and debug information (F4) styled like the original game (#93, #94).
- Much faster simulation of large factories (#101, #102, #103).
- The in-game changelog lists every release, with its version number.

### Fixed

- Constant signal: only one building placed per click (#120).
- Undo and redo restore the exact previous state (#112).
- Display value drawn above its connector (#108).
- Preview of the building in hand: no more flashing hub or white rectangle (#106).
- Map overview markers stay on their point while panning (#99).
- The mouse works again around the bottom toolbar buttons (#98).

</details>

## 0.5.0 – 2026-12-17

### Ajouts

- Assets intégrés à l'exécutable : le jeu se lance seul (#86).
- Écran de chargement pour les grosses sauvegardes (#83, #85).
- Plein écran avec F11 (#75), option VSync et rendu fluide entre deux ticks (#81, #84).
- Raccourcis de placement et de navigation du jeu d'origine (#76, #77).
- Infobulle de forme, avec Alt ou toujours visible (#78).
- Pourcentage d'utilisation des machines (#91), repères de placement et réseau survolé (#90), trait vers le tunnel relié (#92).
- Confirmation de suppression massive et réglage des astuces (#80).
- Réglages « convoyeurs simplifiés » et « textures basse qualité » actifs en jeu (#79).
- Dialogue « Définir l'objet » du générateur constant (#59).
- Objectif de débit du hub et forme demandée sur les câbles (#58), nombre d'améliorations achetables (#57), aide des formes épinglées (#88).
- Mention « projet non officiel » au menu principal (#61).

### Corrections

- Ordre d'affichage des bâtiments voisins et des items qui se chevauchent (#56, #87).
- Voile de la couche câbles (#55) et câbles clignotants dessinés en portes XOR (#60).
- Liste des balises : hauteur maximale, défilement et alignement (#54).
- Simulation déterministe et sauvegardes reproductibles (#68).
- Cadenas de la barre d'outils à la bonne taille (#89).

<details>
<summary>English</summary>

### Added

- Assets embedded in the executable: the game runs on its own (#86).
- Loading screen for large savegames (#83, #85).
- Fullscreen with F11 (#75), VSync option and smooth rendering between two ticks (#81, #84).
- Placement and navigation shortcuts of the original game (#76, #77).
- Shape tooltip, with Alt or always visible (#78).
- Machine usage percentage (#91), placement guides and hovered network (#90), line to the linked tunnel (#92).
- Mass deletion confirmation and hints setting (#80).
- "Simplified belts" and "low quality textures" settings now work in game (#79).
- "Set item" dialog of the constant signal (#59).
- Hub throughput goal and requested shape on wires (#58), number of affordable upgrades (#57), pinned shapes help (#88).
- "Unofficial project" notice in the main menu (#61).

### Fixed

- Draw order of neighbouring buildings and overlapping items (#56, #87).
- Wires layer overlay (#55) and blinking wires drawn as XOR gates (#60).
- Marker list: maximum height, scrolling and alignment (#54).
- Deterministic simulation and reproducible savegames (#68).
- Toolbar padlock at the right size (#89).

</details>

## 0.2.0 – 2026-12-14

### Carte et HUD

- Vue carte : silhouettes, couche câbles et balises comme l'original (#47), avec un seuil de zoom réglable (#49).
- Clic gauche pour déplacer la carte (#48).
- Formes entre accolades dans les noms des balises (#50).
- Indicateur de la vitesse de jeu (#52) et compteur d'images par seconde avec F4 (#53).
- Lecteur de débit : chiffres nets à tous les zooms (#45).
- Correction du plantage à l'ouverture des grosses sauvegardes importées (#51).

### Sauvegardes du jeu d'origine

- Le menu principal sait importer une sauvegarde : celles de Shapez.rust (.shapezsave) et celles du jeu d'origine (.bin, formats 1006 à 1010), converties au format natif.
- Sont repris les bâtiments, signaux, leviers et stockages, le niveau, les améliorations, le stock du hub, la durée de jeu, les repères et les formes épinglées. Les mods et bâtiments inconnus sont signalés sans bloquer l'import.
- Une sauvegarde peut être exportée au format de Shapez.rust ou à celui du jeu d'origine.
- Le dialogue de langue affiche les noms en écriture non latine même sans les polices Noto.
- La vignette couvre tout l'écran : plus de bandes claires sur les écrans larges.
- L'historique affiché dans le jeu montre désormais les versions de Shapez.rust au lieu des notes de version du jeu d'origine.

### Menus fidèles à l'original

- Menu principal du jeu d'origine : logo, liste des sauvegardes, renommage, suppression et dialogue de langue (lot L1).
- Écran des options avec ses onglets Général, Interface, Performances et Avancé, et dialogue de choix défilant (lot L2).
- Les nouveaux réglages agissent en jeu : vignette, bordures, qualité, défilement, volumes continus… (lot L3).
- Menu pause : voile, Reprendre, Options, Quitter et compteurs de la partie (lot L5).
- Améliorations, statistiques (production, arrivage, stock, grille) et dialogue « Couches » en dialogues clairs (lot L6).

### Fondations des menus

- Kit d'interface commun : boutons, dialogues, interrupteurs, curseurs, palettes claire et sombre.
- Échap ouvre le menu pause au lieu de quitter la partie ; la partie s'arrête pendant les menus et dialogues.
- Tous les réglages du jeu d'origine sont enregistrés.
- Écran des contrôles fidèle à l'original, avec réassignation et réinitialisation des touches (lot L4).
- Fenêtre de fin de niveau et pile de notifications (lot L7).
- Écrans À propos, Historique et Mods (lot L8).
- Panneau d'information du bâtiment pendant la pose (lot L9).

### Logo

- Shapez.rust a son logo : l'icône de shapez en orange Rust, sur la fenêtre du jeu, l'exécutable Windows et la version web.

### Rendu et interface comme l'original

- Rendu de la carte rapproché du jeu d'origine : grille sous les chunks, thème clair par défaut, taille des bâtiments, couleurs, inscriptions du hub.
- Clic droit comme l'original : déplacer la carte, supprimer un bâtiment ou tout ce que le curseur traverse.
- Barre des bâtiments en bas, aide des touches, boutons du HUD, repères avec boussole vers le hub, formes épinglées et notifications.
- Corrections de la flèche du hub, des extracteurs, du hub après un retour au menu et du choix de la langue.

<details>
<summary>English</summary>

### Map and HUD

- Map overview: silhouettes, wires layer and markers like the original (#47), with an adjustable zoom threshold (#49).
- Left click to pan the map (#48).
- Shapes in curly braces in marker names (#50).
- Game speed indicator (#52) and frame rate counter with F4 (#53).
- Belt reader: sharp digits at every zoom level (#45).
- Fixed a crash when opening large imported savegames (#51).

### Original game saves

- The main menu can import a savegame: Shapez.rust ones (.shapezsave) and those of the original game (.bin, formats 1006 to 1010), converted to the native format.
- Buildings, signals, levers and storages, the level, upgrades, hub stock, playtime, markers and pinned shapes are kept. Mods and unknown buildings are reported without blocking the import.
- A savegame can be exported in the Shapez.rust format or in the original game's.
- The language dialog shows names in non-Latin scripts even without the Noto fonts.
- The vignette covers the whole screen: no more light bands on wide screens.
- This changelog now shows the Shapez.rust releases instead of the original game's release notes.

### Menus faithful to the original

- Main menu of the original game: logo, savegame list, rename, delete and language dialog (batch L1).
- Options screen with its General, User interface, Performance and Advanced tabs, and a scrolling choice dialog (batch L2).
- The new settings work in game: vignette, borders, quality, scrolling, continuous volumes… (batch L3).
- Pause menu: dimmed background, Continue, Options, Quit and game counters (batch L5).
- Upgrades, statistics (production, delivered, stored, grid) and the 'Layers' dialog as light dialogs (batch L6).

### Menu foundations

- Shared UI kit: buttons, dialogs, toggles, sliders, light and dark palettes.
- Escape opens the pause menu instead of leaving the game; the game stops while menus and dialogs are open.
- Every setting of the original game is saved.
- Keybindings screen faithful to the original, with key rebinding and reset (batch L4).
- Level complete window and notification stack (batch L7).
- About, Changelog and Mods screens (batch L8).
- Building info panel while placing (batch L9).

### Logo

- Shapez.rust has a logo: the shapez icon in Rust orange, on the game window, the Windows executable and the web version.

### Rendering and HUD like the original

- Map rendering closer to the original game: grid under the chunks, light theme by default, building size, colors, hub labels.
- Right click like the original: pan the map, delete a building or everything the cursor crosses.
- Building toolbar at the bottom, keybinding hints, HUD buttons, markers with a compass to the hub, pinned shapes and notifications.
- Fixed the hub arrow, extractors, the hub after returning to the menu, and the language choice.

</details>

## 0.1.0 – 2026-11-26

### M10 – Performances et distribution

- Benchmarks de la simulation ; un tick n'alloue plus rien.
- Chemins de convoyeurs dormants, câbles mis à jour sans balayer tous les bâtiments, rendu limité à l'écran et bâtiments par chunk visible.
- Version web jouable (cargo xtask web).
- Archives de distribution (cargo xtask dist) et publication automatique des versions.

### M9 – Traductions, réglages et sons

- Interface traduite dans les 24 langues du jeu d'origine, avec les polices Noto pour les écritures non latines.
- Écran des paramètres, effets sonores et musique.
- Thèmes clair et sombre, aide pour daltoniens.
- Export de la base en image (F3).
- Réassignation des touches et écran des contrôles.
- Vider les convoyeurs, sous-couches des bâtiments et boîte du signal constant.

### M8 – Couche câbles

- Couche câbles : câbles, leviers, signaux constants et portes logiques.
- Bâtiments câblés : filtre, lecteur, afficheur, stockage, analyseur, comparateur et processeurs virtuels.

### M7 – Confort de construction

- Sélection de zone, copier, couper et coller des plans, annuler et rétablir, repères.
- README : démarrage rapide, guide par plateforme et accessibilité.

### M6 – Sauvegardes

- Format de sauvegarde compressé, vérifié par CRC32, avec migrations.
- Sauvegarde automatique et menu des sauvegardes.

### M5 – Progression

- Améliorations par paliers, mode libre après le niveau 26, statistiques de production et déverrouillage des bâtiments.

### M4 – Simulation jouable

- Convoyeurs identiques au jeu d'origine, extracteurs, tunnels, équilibreurs, processeurs de formes et hub.
- Les 26 niveaux de l'histoire.

### M3 – Placement des bâtiments

- Pose, rotation et suppression des bâtiments sur la carte.

### M2 – Carte et caméra

- Génération de la carte identique au jeu d'origine pour une même graine.
- Caméra : déplacement, zoom vers le curseur et vue d'ensemble.

### M1 – Formes

- Formes, couleurs et leurs opérations, vérifiées contre le code JavaScript d'origine, et dessin des formes.

### M0 – Fondations

- Premiers pas de Shapez.rust : espace de travail Rust et Bevy, simulation à 60 ticks par seconde, import des ressources du jeu d'origine.

<details>
<summary>English</summary>

### M10 – Performance and distribution

- Simulation benchmarks; a tick no longer allocates.
- Sleeping belt paths, wires updated without scanning every building, rendering limited to the screen and buildings per visible chunk.
- Playable web version (cargo xtask web).
- Distribution archives (cargo xtask dist) and automated releases.

### M9 – Translations, settings and sound

- Interface translated into the 24 languages of the original game, with Noto fonts for non-Latin scripts.
- Settings screen, sound effects and music.
- Light and dark themes, colorblind mode.
- Export the base as an image (F3).
- Key rebinding and keybindings screen.
- Clearing belts, building sub-layers and the constant signal dialog.

### M8 – Wires layer

- Wires layer: wires, levers, constant signals and logic gates.
- Wired buildings: filter, reader, display, storage, analyzer, comparator and virtual processors.

### M7 – Building comfort

- Area selection, copying, cutting and pasting blueprints, undo and redo, markers.
- README: quick start, per-platform guide and accessibility.

### M6 – Savegames

- Compressed savegame format, checked with CRC32, with migrations.
- Autosave and savegame menu.

### M5 – Progression

- Tiered upgrades, freeplay after level 26, production statistics and building unlocks.

### M4 – Playable simulation

- Belts identical to the original game, extractors, tunnels, balancers, shape processors and the hub.
- The 26 story levels.

### M3 – Building placement

- Placing, rotating and deleting buildings on the map.

### M2 – Map and camera

- Map generation identical to the original game for the same seed.
- Camera: panning, zooming towards the cursor and map overview.

### M1 – Shapes

- Shapes, colors and their operations, checked against the original JavaScript code, and shape drawing.

### M0 – Foundations

- First steps of Shapez.rust: Rust and Bevy workspace, simulation at 60 ticks per second, import of the original game's assets.

</details>
