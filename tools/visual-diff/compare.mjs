// Mesure des écarts entre deux captures. Fonctions pures sur des pixels RGBA : elles
// tournent dans le navigateur (`browser.mjs`) comme dans les tests Node.

/** Distance OKLab (×100) à partir de laquelle un écart de couleur compte ; 2 se devine à peine. */
export const COLOR_TOLERANCE = 6;
/** Décalage accepté, en pixels : le lissage et le placement du texte diffèrent toujours un peu. */
export const SHIFT_TOLERANCE = 2;
/** Côté des cases qui regroupent les pixels différents en écarts. */
const CELL = 12;
/** Pixels différents à partir desquels une case compte. */
const CELL_MIN_PIXELS = 6;

const LINEAR = Float32Array.from({ length: 256 }, (_, i) => {
    const c = i / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
});

/** Pixels RGBA en OKLab ×100, trois valeurs par pixel. L'alpha est ignoré. */
export function toLab(rgba) {
    const lab = new Float32Array((rgba.length / 4) * 3);
    for (let i = 0, o = 0; i < rgba.length; i += 4, o += 3) {
        const r = LINEAR[rgba[i]];
        const g = LINEAR[rgba[i + 1]];
        const b = LINEAR[rgba[i + 2]];
        const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
        const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
        const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
        lab[o] = 100 * (0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s);
        lab[o + 1] = 100 * (1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s);
        lab[o + 2] = 100 * (0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s);
    }
    return lab;
}

/** Carré de la distance entre les couleurs aux indices `i` de `a` et `j` de `b`. */
function squared(a, i, b, j) {
    const l = a[i] - b[j];
    const m = a[i + 1] - b[j + 1];
    const s = a[i + 2] - b[j + 2];
    return l * l + m * m + s * s;
}

const ACCEPTED = COLOR_TOLERANCE * COLOR_TOLERANCE;

/**
 * Plus petite distance entre le pixel (x, y) de `a` et ses voisins dans `b`, ou 0 dès
 * qu'un voisin est accepté.
 */
function nearest(a, b, x, y, width, height) {
    const i = (y * width + x) * 3;
    let best = Infinity;
    const right = Math.min(width - 1, x + SHIFT_TOLERANCE);
    const bottom = Math.min(height - 1, y + SHIFT_TOLERANCE);
    for (let v = Math.max(0, y - SHIFT_TOLERANCE); v <= bottom; ++v) {
        for (let u = Math.max(0, x - SHIFT_TOLERANCE); u <= right; ++u) {
            const d = squared(a, i, b, (v * width + u) * 3);
            if (d <= ACCEPTED) return 0;
            if (d < best) best = d;
        }
    }
    return Math.sqrt(best);
}

const contains = ({ x, y, width, height }, px, py) =>
    px >= x && px < x + width && py >= y && py < y + height;

/**
 * Carte des écarts : pour chaque pixel, la distance de couleur restante une fois les
 * petits décalages acceptés, dans les deux sens (ce qui manque comme ce qui est en trop).
 * 0 sous la tolérance et dans les zones de `ignore`.
 */
export function differenceMap(original, port, width, height, ignore = []) {
    if (original.length !== port.length || original.length !== width * height * 4) {
        throw new Error("les deux captures n'ont pas la même taille");
    }
    const a = toLab(original);
    const b = toLab(port);
    const map = new Float32Array(width * height);
    for (let y = 0; y < height; ++y) {
        for (let x = 0; x < width; ++x) {
            const i = y * width + x;
            if (squared(a, i * 3, b, i * 3) <= ACCEPTED) continue;
            if (ignore.some(zone => contains(zone, x, y))) continue;
            map[i] = Math.max(nearest(a, b, x, y, width, height), nearest(b, a, x, y, width, height));
        }
    }
    return map;
}

/**
 * Part des pixels différents dans chaque zone, en pour cent. Un pixel appartient à la
 * première zone qui le contient ; `rest` nomme celle des pixels restants.
 */
export function zoneScores(map, width, height, zones, rest, ignore = []) {
    const scores = [...zones.map(z => z.name), rest].map(name => ({ name, pixels: 0, different: 0 }));
    for (let y = 0; y < height; ++y) {
        for (let x = 0; x < width; ++x) {
            if (ignore.some(zone => contains(zone, x, y))) continue;
            const found = zones.findIndex(zone => contains(zone, x, y));
            const score = scores[found < 0 ? zones.length : found];
            score.pixels++;
            if (map[y * width + x] > 0) score.different++;
        }
    }
    return scores.map(s => ({ ...s, percent: s.pixels ? (100 * s.different) / s.pixels : 0 }));
}

/**
 * Regroupe les pixels différents voisins en écarts, du plus important au moins
 * important : surface touchée × différence de couleur.
 */
export function findDifferences(map, width, height) {
    const columns = Math.ceil(width / CELL);
    const rows = Math.ceil(height / CELL);
    const count = new Uint32Array(columns * rows);
    const weight = new Float64Array(columns * rows);
    for (let y = 0; y < height; ++y) {
        for (let x = 0; x < width; ++x) {
            const d = map[y * width + x];
            if (d === 0) continue;
            const cell = Math.floor(y / CELL) * columns + Math.floor(x / CELL);
            count[cell]++;
            weight[cell] += d;
        }
    }
    const seen = new Uint8Array(columns * rows);
    const found = [];
    for (let start = 0; start < count.length; ++start) {
        if (seen[start] || count[start] < CELL_MIN_PIXELS) continue;
        seen[start] = 1;
        const stack = [start];
        let [left, top, right, bottom] = [columns, rows, 0, 0];
        let pixels = 0;
        let total = 0;
        while (stack.length) {
            const cell = stack.pop();
            const cx = cell % columns;
            const cy = (cell - cx) / columns;
            left = Math.min(left, cx);
            right = Math.max(right, cx);
            top = Math.min(top, cy);
            bottom = Math.max(bottom, cy);
            pixels += count[cell];
            total += weight[cell];
            for (let v = Math.max(0, cy - 1); v <= Math.min(rows - 1, cy + 1); ++v) {
                for (let u = Math.max(0, cx - 1); u <= Math.min(columns - 1, cx + 1); ++u) {
                    const next = v * columns + u;
                    if (seen[next] || count[next] < CELL_MIN_PIXELS) continue;
                    seen[next] = 1;
                    stack.push(next);
                }
            }
        }
        const x = left * CELL;
        const y = top * CELL;
        found.push({
            x,
            y,
            width: Math.min(width, (right + 1) * CELL) - x,
            height: Math.min(height, (bottom + 1) * CELL) - y,
            pixels,
            color: total / pixels,
            weight: total,
        });
    }
    return found.sort((a, b) => b.weight - a.weight);
}

/** Image de la carte : l'original en gris clair, les écarts du jaune au rouge. */
export function heatmap(original, map) {
    const out = new Uint8ClampedArray(original.length);
    for (let i = 0; i < map.length; ++i) {
        const p = i * 4;
        if (map[i] > 0) {
            out[p] = 230;
            out[p + 1] = Math.max(0, 190 - map[i] * 6);
            out[p + 2] = 0;
        } else {
            const grey = 0.3 * original[p] + 0.59 * original[p + 1] + 0.11 * original[p + 2];
            out[p] = out[p + 1] = out[p + 2] = 190 + grey * 0.25;
        }
        out[p + 3] = 255;
    }
    return out;
}
