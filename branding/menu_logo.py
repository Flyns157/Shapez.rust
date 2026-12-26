"""Dessine le logo du menu principal : l'icône du portage sur un disque sombre et le nom
« Shapez.rust », aux mesures du logo de shapez.io (`res/logo.png`).

Usage : python3 menu_logo.py <Quicksand[wght].ttf> <logo.png> <sortie.png>
"""
import sys
from PIL import Image, ImageDraw, ImageFont

font_path, icon_path, out = sys.argv[1:]

# Toutes les mesures sont en pixels de `res/logo.png` (180 de haut) ; la sortie est deux
# fois plus grande, et le dessin quatre fois plus que la sortie pour lisser les bords.
SCALE = 8
TEXT = "Shapez.rust"
BASELINE = 134
HEIGHT = 180


def px(v):
    return round(v * SCALE)


font = ImageFont.truetype(font_path, px(163))
font.set_variation_by_axes([600])
# Lettres plus serrées que la police, comme dans l'original.
TRACKING = -4.5

# Position de chaque lettre, crénage compris.
x, letters = 202 - font.getbbox(TEXT[0], anchor="ls")[0] / SCALE, []
for i, c in enumerate(TEXT):
    letters.append((x, c))
    pair = TEXT[i : i + 2]
    advance = font.getlength(pair) - font.getlength(pair[1:])
    x += advance / SCALE + TRACKING
last_x, last = letters[-1]
width = int(last_x + font.getbbox(last, anchor="ls")[2] / SCALE) + 4

size = (px(width), px(HEIGHT))
mask = Image.new("L", size)
draw = ImageDraw.Draw(mask)
for x, c in letters:
    draw.text((px(x), px(BASELINE)), c, font=font, fill=255, anchor="ls")

logo = Image.new("RGBA", size)
# Disque de l'original : 171 de diamètre, collé au bord gauche.
ImageDraw.Draw(logo).ellipse((0, px(1), px(171), px(172)), fill=(60, 69, 79, 36))

icon = Image.open(icon_path).convert("RGBA")
# L'icône occupe les pixels 26 à 487 de `logo.png`, et 20 à 152 dans l'original.
ratio = 132 / 461
icon = icon.resize([px(side * ratio) for side in icon.size], Image.LANCZOS)
logo.alpha_composite(icon, (px(20 - 26 * ratio), px(21 - 24 * ratio)))

# Ombre portée, puis lettres blanches.
for color, alpha, (dx, dy) in (((47, 47, 52), 61, (1, 6)), ((255, 255, 255), 255, (0, 0))):
    layer = Image.new("RGBA", size, (*color, 0))
    layer.paste((*color, alpha), (px(dx), px(dy)), mask)
    logo.alpha_composite(layer)

logo.resize((width * 2, HEIGHT * 2), Image.LANCZOS).save(out)
