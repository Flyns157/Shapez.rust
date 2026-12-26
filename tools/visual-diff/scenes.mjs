// Usines des scènes de partie, posées par le code du jeu d'origine puis ouvertes dans les
// deux jeux par la même sauvegarde. Rotations : 0 haut, 90 droite, 180 bas, 270 gauche.

/** Convoyeurs qui passent par ces tuiles, en ligne droite d'un point au suivant. */
export function belts(...points) {
    const path = [];
    for (let i = 1; i < points.length; ++i) {
        const [x0, y0] = points[i - 1];
        const [x1, y1] = points[i];
        if (x0 !== x1 && y0 !== y1) throw new Error("les convoyeurs vont tout droit");
        const length = Math.abs(x1 - x0) + Math.abs(y1 - y0);
        const dx = Math.sign(x1 - x0);
        const dy = Math.sign(y1 - y0);
        const rotation = dx ? (dx > 0 ? 90 : 270) : dy > 0 ? 180 : 0;
        const last = i === points.length - 1 ? length : length - 1;
        for (let n = 0; n <= last; ++n) {
            path.push({ building: "belt", x: x0 + dx * n, y: y0 + dy * n, rotation });
        }
    }
    return path;
}

const SEED = 1234;

export const SCENES = {
    /** Début de partie : le hub seul. */
    start: { seed: SEED, level: 1, stored: {}, buildings: [] },
    /** Tutoriel : un extracteur à relier au hub. */
    belts: {
        seed: SEED,
        level: 1,
        stored: {},
        buildings: [{ building: "miner", x: -10, y: 4, rotation: 90 }],
    },
    /** Tutoriel : un découpeur sans poubelle. */
    trash: {
        seed: SEED,
        level: 2,
        stored: { CuCuCuCu: 30 },
        buildings: [{ building: "cutter", x: -8, y: 5, rotation: 0 }],
    },
    /** Tutoriel et vidéo d'aide du niveau 3, qui occupent la même place. */
    rectangles: { seed: SEED, level: 3, stored: { CuCuCuCu: 30 }, buildings: [] },
    /** Vidéo d'aide seule. */
    video: { seed: SEED, level: 4, stored: { CuCuCuCu: 30 }, buildings: [] },
    /** Petite usine au niveau 21 : tous les bâtiments de la barre sont débloqués. */
    factory: {
        seed: SEED,
        level: 21,
        stored: { CuCuCuCu: 1234, "CbCbCbRb:CwCwCwCw": 400 },
        buildings: [
            // Chaîne d'extracteurs vers le hub.
            { building: "miner", x: -10, y: 4, rotation: 90 },
            { building: "miner", variant: "chainable", x: -11, y: 4, rotation: 90 },
            { building: "miner", variant: "chainable", x: -10, y: 3, rotation: 180 },
            ...belts([-9, 4], [-6, 4], [-6, 0], [-3, 0]),
            // Découpeur : une moitié au hub, l'autre à la poubelle.
            { building: "miner", x: -8, y: 7, rotation: 90 },
            ...belts([-7, 7], [-5, 7]),
            { building: "cutter", x: -4, y: 7, rotation: 90 },
            { building: "trash", x: -3, y: 8 },
            ...belts([-3, 7], [0, 7], [0, 2]),
            // Un exemplaire de chaque machine.
            { building: "rotater", x: -8, y: 11 },
            { building: "stacker", x: -6, y: 11 },
            { building: "painter", x: -3, y: 11 },
            { building: "mixer", x: 0, y: 11 },
            { building: "balancer", x: 3, y: 11 },
            { building: "storage", x: 6, y: 10 },
            { building: "underground_belt", x: 9, y: 12 },
        ],
    },
};

/** Tuiles à survoler dans `factory`, avec ce qui s'y trouve. */
export const HOVER_TARGETS = [
    ["le hub", 0, -1],
    ["un convoyeur", -6, 2],
    ["un extracteur", -10, 4],
    ["un extracteur en chaîne", -11, 4],
    ["un découpeur", -4, 7],
    ["une poubelle", -3, 8],
    ["un pivoteur", -8, 11],
    ["un combineur", -6, 11],
    ["un peintre", -3, 11],
    ["un mélangeur", 0, 11],
    ["un répartiteur", 3, 11],
    ["un stockage", 6, 10],
    ["un tunnel", 9, 12],
    ["un gisement", 5, 6],
];
/** Tuile vide, loin de tout. */
export const EMPTY_TILE = [12, 1];
