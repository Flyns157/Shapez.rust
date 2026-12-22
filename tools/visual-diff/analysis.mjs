// Rapprochement des éléments d'interface des deux jeux. Fonctions pures.

const normalized = text =>
    text
        .normalize("NFD")
        .replace(/[^\p{L}\p{N}]/gu, "")
        .toLowerCase();

const center = e => [e.x + e.width / 2, e.y + e.height / 2];
const gap = (a, b) => Math.hypot(center(a)[0] - center(b)[0], center(a)[1] - center(b)[1]);

function overlap(a, b) {
    const width = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
    const height = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
    return width > 0 && height > 0 ? width * height : 0;
}

/** Part commune de deux rectangles, de 0 à 1. */
export function similarity(a, b) {
    const common = overlap(a, b);
    return common / (a.width * a.height + b.width * b.height - common);
}

/** Vrai si chaque dimension va au plus du simple au triple. */
function sameSize(a, b) {
    const close = (p, q) => Math.max(p, q) <= 3 * Math.min(p, q);
    return close(a.width, b.width) && close(a.height, b.height);
}

/** Vrai si le centre de l'élément est dans la fenêtre. */
export function onScreen(element, width, height) {
    const [x, y] = center(element);
    return x >= 0 && y >= 0 && x < width && y < height;
}

/**
 * Associe chaque élément de l'original au sien dans le portage : même texte d'abord, au
 * plus près, puis même endroit, puis même rang de haut en bas parmi les éléments sans
 * texte, de taille proche et sur la même colonne. Renvoie les paires, ce qui manque et ce
 * qui est en trop.
 */
export function matchElements(original, port) {
    const free = new Set(port);
    const pairs = [];
    const take = (a, b) => {
        pairs.push({ original: a, port: b });
        free.delete(b);
        rest.delete(a);
    };
    const rest = new Set(original);
    for (const a of original) {
        const text = normalized(a.text);
        const same = text && [...free].filter(b => normalized(b.text) === text);
        if (same && same.length) take(a, same.sort((b, c) => gap(a, b) - gap(a, c))[0]);
    }
    const near = [];
    for (const a of rest) {
        for (const b of free) {
            const score = similarity(a, b);
            const close = gap(a, b) < Math.max(a.width, a.height);
            if (sameSize(a, b) && (score > 0.2 || close)) near.push({ a, b, score });
        }
    }
    for (const { a, b } of near.sort((p, q) => q.score - p.score)) {
        if (rest.has(a) && free.has(b)) take(a, b);
    }
    const downwards = set => [...set].filter(e => !normalized(e.text)).sort((p, q) => p.y - q.y || p.x - q.x);
    for (const a of downwards(rest)) {
        const column = b => Math.abs(center(a)[0] - center(b)[0]) < 1.5 * a.width;
        const next = downwards(free).find(b => sameSize(a, b) && column(b));
        if (next) take(a, next);
    }
    return { pairs, missing: [...rest], extra: [...free] };
}

/** Points à survoler : une grille dans l'élément, en deçà de ses coins arrondis. */
export function gridInside({ x, y, width, height }, columns = 5, rows = 3) {
    const margin = 0.16;
    const at = (start, size, i, count) => start + size * (margin + ((1 - 2 * margin) * i) / (count - 1));
    const points = [];
    for (let r = 0; r < rows; ++r) {
        for (let c = 0; c < columns; ++c) points.push([at(x, width, c, columns), at(y, height, r, rows)]);
    }
    return points;
}

/** Part des points où l'élément `id` est bien sous le curseur. */
export function coverage(hits, id) {
    return hits.filter(hit => hit.elements.includes(id)).length / hits.length;
}
