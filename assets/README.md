# assets/

Dossier rempli par `cargo xtask import-assets` (sprites, sons, polices et traductions
du jeu d'origine), ignoré par git sauf ce fichier.

À la compilation, son contenu (hors musique) est intégré à l'exécutable par le crate
`shapez_assets` : le binaire se lance donc seul, n'importe où. Importez les assets
**avant** de compiler une version à distribuer. Un fichier présent sur disque (ce
dossier pendant `cargo run`, ou `assets/` à côté de l'exécutable) passe avant la copie
intégrée.
