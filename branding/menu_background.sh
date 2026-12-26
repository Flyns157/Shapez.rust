#!/bin/sh
# Prépare la vidéo de fond du menu principal (`res/bg_render.webm` de shapez.io) pour
# Bevy, qui ne lit pas les vidéos : une seule image JPEG où les 138 vues se suivent en 12
# colonnes (30 par seconde), de gauche à droite puis de haut en bas.
#
# Le flou du CSS (`filter: blur(10px)` à l'échelle de l'interface, soit 16 pixels de la
# vidéo) est appliqué ici. Des vues de 152 × 96 suffisent alors : agrandies, elles ne
# perdent rien de visible. Ces deux tailles sont des multiples de 8, pour que les blocs
# JPEG ne débordent pas d'une vue sur l'autre.
#
# Usage : menu_background.sh <bg_render.webm> <sortie.jpg>
set -eu
ffmpeg -v error -y -i "$1" -frames:v 1 -update 1 -q:v 3 -vf "\
fps=30,scale=in_color_matrix=bt709,format=gbrp,gblur=sigma=16:steps=3,\
scale=152:96:flags=area,tile=12x12,\
scale=out_color_matrix=bt601:out_range=full,format=yuvj444p" "$2"
