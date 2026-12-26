# Historique des versions

Les versions suivent [SemVer](https://semver.org/lang/fr/). Chaque pull request qui
change le comportement du jeu ajoute une ligne sous « Non publié ».

## Non publié

## 0.6.0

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

### Corrections

- Générateur constant : un seul bâtiment posé par clic (#120).
- Annuler et rétablir rendent exactement l'état d'avant (#112).
- Valeur des afficheurs dessinée au-dessus de leur connecteur (#108).
- Aperçu du bâtiment en main : plus de hub ni de rectangle blanc furtifs (#106).
- Balises de la vue carte fixées à leur point pendant le déplacement (#99).
- La souris agit de nouveau autour des boutons de la barre du bas (#98).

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
