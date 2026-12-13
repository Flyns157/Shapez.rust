"""Remplace le gris bleuté de l'icône de shapez.io par l'orange de Rust.

Usage : python3 recolor.py <favicon.png d'origine> <sortie.png>
"""
import sys
import numpy as np
from PIL import Image
src, out = sys.argv[1], sys.argv[2]
im = np.asarray(Image.open(src).convert('RGBA')).astype(np.int32)
G = np.array([137, 147, 180]); O = np.array([0xD3, 0x45, 0x16])
rgb = im[..., :3]
# « Bleuté » : b - r vaut 43 sur le gris d'origine, ~5 sur le blanc et l'ombre.
w = np.clip(((rgb[..., 2] - rgb[..., 0]) - 10) / (43 - 10), 0, 1)[..., None]
# Fraction de gris dans le pixel (mélange linéaire avec du blanc ou de l'ombre).
new = rgb + w * (O - G)
im[..., :3] = np.clip(np.rint(new), 0, 255)
Image.fromarray(im.astype(np.uint8), 'RGBA').save(out)
