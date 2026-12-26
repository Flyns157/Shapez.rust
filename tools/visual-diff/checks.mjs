// Contrôles joués dans les deux jeux. Chacun ajoute à `report` des captures comparées
// (apparence) ou des constats (fonctionnement).

import path from "node:path";

import { coverage, gridInside, matchElements, onScreen } from "./analysis.mjs";
import { EMPTY_TILE, HOVER_TARGETS } from "./scenes.mjs";

const FULL_HD = { width: 1920, height: 1080 };
/** Tailles de fenêtre : écran courant, petit, ultra-large, et presque carré. */
const SIZES = [FULL_HD, { width: 1280, height: 720 }, { width: 3440, height: 1440 }, { width: 1000, height: 900 }];
const sizeName = ({ width, height }) => `${width}×${height}`;
const THEMES = { light: "clair", dark: "sombre" };

const CAMERA = { x: -3, y: 4, zoom: 1.5 };

/** Pixels différents : en dessous du premier rien n'a changé, au-dessus du second c'est net. */
const REACTION_PIXELS = [100, 250];

/** Vrai si un seul des deux jeux a nettement réagi : `a`, pas `b`. */
const onlyFirst = (a, b) => a >= REACTION_PIXELS[1] && b === 0;

/** Pixels qui diffèrent entre deux captures, 0 si presque rien n'a changé. */
async function reaction(comparer, before, after) {
    const { differences } = await comparer.compare(before, after);
    const pixels = differences.reduce((n, d) => n + d.pixels, 0);
    return pixels < REACTION_PIXELS[0] ? 0 : pixels;
}

/** Position à l'écran du centre d'une tuile. */
export function tileOnScreen([x, y], camera, { width, height }) {
    return [
        (x + 0.5 - camera.x) * 32 * camera.zoom + width / 2,
        (y + 0.5 - camera.y) * 32 * camera.zoom + height / 2,
    ];
}

async function tap(game, code) {
    await game.key(code, true);
    await game.play(1);
    await game.key(code, false);
    await game.play(1);
}

async function click(game, [x, y]) {
    await game.move(x, y);
    await game.play(1);
    await game.button("left", true);
    await game.play(1);
    await game.button("left", false);
    await game.play(1);
}

/**
 * Ce que le menu de Shapez.rust ne reprend pas, volontairement (`screens/main_menu`) : le
 * rapport le montre à part, et compare le reste comme si l'original ne l'avait pas.
 */
const MENU_GAPS = {
    texts: [
        "le fond est uni, sans la vidéo floutée d'une usine",
        "pas de bannières shapez 2, puzzlez et DLC, ni de connexion Steam : le panneau est donc centré",
        "pas de liens Patreon, GitHub, Discord et Reddit, ni de logo tobspr",
        "logo et nom propres au projet, mention « non officiel » et galerie « Formes »",
    ],
    hide: ".fullscreenBackgroundVideo, .sideContainer, .steamSso, .socialLinks, .footer .author",
    keepWidth: ".mainContainer",
    mask: ".logo",
};

const START = { x: -5, y: 2, zoom: 1.25 };

/** Scène du tutoriel, avec le bâtiment de la touche `code` en main. */
const tutorialView = (id, title, scene, code) => ({
    id,
    title: `Tutoriel : ${title}`,
    open: { screen: "game", scene, camera: START },
    async steps(game, size) {
        await game.move(...tileOnScreen([3, 6], START, size));
        await game.play(2);
        if (code) await tap(game, code);
        await game.play(60);
    },
    sizes: [FULL_HD],
});

/** Écrans et scènes comparés, dans chaque thème et chaque taille indiqués. */
const VIEWS = [
    { id: "menu", title: "Menu principal", open: { screen: "menu" }, known: MENU_GAPS, sizes: SIZES },
    { id: "options", title: "Options", open: { screen: "settings" }, sizes: SIZES },
    { id: "controles", title: "Contrôles", open: { screen: "keybindings" }, sizes: [FULL_HD] },
    { id: "mods", title: "Mods", open: { screen: "mods" }, sizes: [FULL_HD] },
    { id: "a-propos", title: "À propos", open: { screen: "about" }, sizes: [FULL_HD] },
    {
        id: "debut",
        title: "Début de partie",
        open: { screen: "game", scene: "start", camera: START },
        steps: game => game.play(60),
        sizes: [FULL_HD, SIZES[1]],
    },
    tutorialView("tuto-extracteur", "extracteur en main", "start", "Digit4"),
    tutorialView("tuto-convoyeur", "convoyeur en main", "belts", "Digit1"),
    tutorialView("tuto-poubelle", "poubelle en main", "trash", "Digit0"),
    tutorialView("tuto-carres", "niveau 3", "rectangles"),
    tutorialView("tuto-video", "vidéo du niveau 4", "video"),
    {
        id: "usine",
        title: "Usine",
        open: { screen: "game", scene: "factory", camera: CAMERA },
        steps: game => game.play(600),
        sizes: SIZES,
    },
    {
        id: "usine-proche",
        title: "Usine, zoom proche",
        open: { screen: "game", scene: "factory", camera: { x: -5, y: 6, zoom: 3 } },
        steps: game => game.play(600),
        sizes: [FULL_HD],
    },
    {
        id: "vue-carte",
        title: "Vue carte",
        open: { screen: "game", scene: "factory", camera: { x: 0, y: 0, zoom: 0.4 } },
        steps: game => game.play(60),
        sizes: [FULL_HD],
    },
    {
        id: "pose",
        title: "Pose d'un extracteur",
        open: { screen: "game", scene: "factory", camera: CAMERA },
        async steps(game, size) {
            await game.move(...tileOnScreen([5, 6], CAMERA, size));
            await game.play(2);
            await tap(game, "Digit4");
            await game.play(60);
        },
        sizes: [FULL_HD],
    },
    {
        id: "pause",
        title: "Menu pause",
        open: { screen: "game", scene: "factory", camera: CAMERA },
        async steps(game) {
            await game.play(60);
            await tap(game, "Escape");
            await game.play(30);
        },
        sizes: [FULL_HD],
    },
];

/** Combinaisons de thème et de taille : le sombre n'est vérifié qu'à la taille courante. */
export const VARIANTS = [
    ...SIZES.map(size => ({ theme: "light", size })),
    { theme: "dark", size: FULL_HD },
];

/** Captures de tous les écrans d'une variante, et place de leurs éléments. */
export async function compareViews({ games, comparer, report, only }, { theme, size }) {
    for (const view of VIEWS) {
        if (!view.sizes.includes(size) || (only && !only.includes(view.id))) continue;
        const name = `${view.id}-${theme}-${size.width}x${size.height}`;
        const title = `${view.title}, ${THEMES[theme]}, ${sizeName(size)}`;
        report.log(title);
        let ignore = [];
        const seen = await games.both(async (game, side) => {
            await game.open(view.open);
            await view.steps?.(game, size);
            if (view.known && side === "original") {
                await game.shot(path.join(report.dir, `${name}-original-entier.png`));
                ignore = await game.removeKnownGaps(view.known);
            }
            const inspected = await game.inspect();
            await game.shot(path.join(report.dir, `${name}-${side}.png`));
            const list = inspected.elements.filter(e => onScreen(e, size.width, size.height));
            // Part de chaque élément qui répond vraiment au curseur.
            for (const element of list) {
                element.coverage = coverage(await game.probe(gridInside(element)), element.id);
            }
            return list;
        });
        const heatmap = `${name}-ecarts.png`;
        const result = await comparer.compare(`${name}-original.png`, `${name}-rust.png`, { heatmap, ignore });
        report.views.push({ name, title, known: view.known?.texts, theme, size, heatmap, ...result });
        compareElements(report, { name, title, screen: view.title, size }, seen);
    }
}

/** Constats sur la place, la taille et la surface sensible des éléments. */
function compareElements(report, where, { original, rust }) {
    const { pairs, missing, extra } = matchElements(original, rust);
    const label = e => e.text || e.name || e.image || "sans nom";
    const box = ({ x, y, width, height }) => ({ x, y, width, height });
    const percent = ratio => `${Math.round(100 * ratio)} %`;
    const find = (kind, a, text, b) =>
        report.find(kind, where, text, { element: label(a), box: box(a), port: b && box(b) });
    for (const e of missing) find("absent", e, "absent, ou ne réagit pas au curseur");
    for (const { original: a, port: b } of pairs) {
        const width = b.width / a.width;
        const height = b.height / a.height;
        if (Math.max(width, height) > 1.15 || Math.min(width, height) < 0.87) {
            find("taille", a, `${percent(width)} de la largeur et ${percent(height)} de la hauteur d'origine`, b);
        }
        const dx = Math.round(b.x + b.width / 2 - a.x - a.width / 2);
        const dy = Math.round(b.y + b.height / 2 - a.y - a.height / 2);
        if (Math.hypot(dx, dy) > 0.015 * Math.min(where.size.width, where.size.height)) {
            const horizontal = dx && `${Math.abs(dx)} px à ${dx > 0 ? "droite" : "gauche"}`;
            const vertical = dy && `${Math.abs(dy)} px plus ${dy > 0 ? "bas" : "haut"}`;
            find("position", a, [horizontal, vertical].filter(Boolean).join(" et "), b);
        }
        if (b.coverage < a.coverage - 0.2) {
            const text = `répond sur ${percent(b.coverage)} de sa surface, ${percent(a.coverage)} dans l'original`;
            find("sensible", a, text, b);
        }
    }
    report.elements.push({ ...where, pairs, missing, extra });
}

/** Clique chaque élément et vérifie que l'image change dans Shapez.rust comme dans l'original. */
export async function checkClicks({ games, comparer, report }) {
    const screens = [
        { id: "menu", title: "Menu principal", open: { screen: "menu" } },
        { id: "options", title: "Options", open: { screen: "settings" } },
        { id: "partie", title: "Partie", open: { screen: "game", scene: "factory", camera: CAMERA } },
    ];
    for (const screen of screens) {
        report.log(`clics : ${screen.title}`);
        const where = { name: `clics-${screen.id}`, title: screen.title, size: FULL_HD };
        const lists = await games.both(async game => {
            await game.open(screen.open);
            const { elements } = await game.inspect();
            return elements.filter(e => onScreen(e, FULL_HD.width, FULL_HD.height));
        });
        const { pairs } = matchElements(lists.original, lists.rust);
        // Quitter fermerait le jeu, Importer ouvrirait une fenêtre du système, et l'original
        // confirme l'enregistrement après un délai réel, que le temps piloté ne suit pas.
        const skipped = /exit|import|save/i;
        const tested = pairs.filter(({ original }) => !skipped.test(original.name));
        const reactions = await games.both(async (game, side) => {
            const shot = async file => {
                await game.move(...game.parking);
                await game.play(30);
                await game.shot(path.join(report.dir, file));
            };
            const changed = [];
            const before = `clic-${screen.id}-${side}-avant.png`;
            const after = `clic-${screen.id}-${side}-apres.png`;
            await game.open(screen.open);
            await shot(before);
            for (const pair of tested) {
                const e = side === "original" ? pair.original : pair.port;
                await click(game, [e.x + e.width / 2, e.y + e.height / 2]);
                await shot(after);
                changed.push(await reaction(comparer, before, after));
                if (changed.at(-1) > 0) {
                    await game.open(screen.open);
                    await shot(before);
                }
            }
            return changed;
        });
        tested.forEach(({ original }, i) => {
            const label = original.text || original.name;
            const [a, b] = [reactions.original[i], reactions.rust[i]];
            report.clicks.push({ screen: screen.title, label, original: a, rust: b });
            if (onlyFirst(a, b)) report.find("clic", where, `cliquer sur « ${label} » ne change rien`, {});
            if (onlyFirst(b, a)) report.find("clic", where, `cliquer sur « ${label} » réagit, pas dans l'original`, {});
        });
    }
}

/**
 * Zones de la fenêtre où la carte ne reçoit pas la souris, un convoyeur en main puis rien
 * en main, au début (barre presque toute verrouillée) et avec une barre complète.
 */
export async function checkMapReach({ games, report }) {
    const step = 20;
    const points = [];
    for (let y = step / 2; y < FULL_HD.height; y += step) {
        for (let x = step / 2; x < FULL_HD.width; x += step) points.push([x, y]);
    }
    for (const [scene, sceneTitle] of [["start", "Début de partie"], ["factory", "Usine"]]) {
        report.log(`zones où la carte répond : ${sceneTitle}`);
        const open = { screen: "game", scene, camera: CAMERA };
        const reach = await games.both(async (game, side) => {
            await game.open(open);
            await game.play(10);
            await game.shot(path.join(report.dir, `carte-${scene}-pan-${side}.png`));
            const pan = (await game.probe(points)).map(hit => hit.pan);
            await tap(game, "Digit1");
            await game.play(10);
            await game.shot(path.join(report.dir, `carte-${scene}-map-${side}.png`));
            return { pan, map: (await game.probe(points)).map(hit => hit.map) };
        });
        for (const [use, action, title] of [
            ["map", "poser un bâtiment", "un convoyeur en main"],
            ["pan", "déplacer la carte", "rien en main"],
        ]) {
            const blocked = [];
            const through = [];
            points.forEach(([x, y], i) => {
                const cell = { x: x - step / 2, y: y - step / 2, width: step, height: step };
                if (reach.original[use][i] && !reach.rust[use][i]) blocked.push(cell);
                if (!reach.original[use][i] && reach.rust[use][i]) through.push(cell);
            });
            const name = `carte-${scene}-${use}`;
            const where = { name, title: `${sceneTitle}, ${title}`, size: FULL_HD };
            const entry = { name, title: where.title, step, blocked, through };
            report.reach.push(entry);
            for (const [cells, text] of [
                [blocked, `impossible de ${action}, contrairement à l'original`],
                [through, `on peut ${action} à travers l'interface, pas dans l'original`],
            ]) {
                for (const area of joinCells(cells, step)) {
                    report.find("carte", where, `${text} : ${describe(area)}`, { box: area });
                }
            }
            // Preuve : poser vraiment un convoyeur dans la plus grande zone bloquée.
            const [area] = joinCells(blocked, step);
            if (area && use === "map") {
                const point = blockedPoint(area, blocked);
                await games.both(async (game, side) => {
                    await game.open(open);
                    await tap(game, "Digit1");
                    await click(game, point);
                    await tap(game, "Digit1");
                    await game.move(...game.parking);
                    await game.play(10);
                    await game.shot(path.join(report.dir, `${name}-pose-${side}.png`));
                });
                entry.placed = { point, name: `${name}-pose` };
            }
        }
    }
}

function blockedPoint(area, cells) {
    const inside = cells.filter(
        c => c.x >= area.x && c.x < area.x + area.width && c.y >= area.y && c.y < area.y + area.height
    );
    const cell = inside[Math.floor(inside.length / 2)];
    return [cell.x + cell.width / 2, cell.y + cell.height / 2];
}

const describe = ({ x, y, width, height }) =>
    `rectangle de ${width}×${height} px depuis (${x}, ${y})`;

/** Regroupe les cases voisines en rectangles englobants, du plus grand au plus petit. */
export function joinCells(cells, step) {
    const free = new Map(cells.map(c => [`${c.x},${c.y}`, c]));
    const areas = [];
    for (const start of cells) {
        if (!free.delete(`${start.x},${start.y}`)) continue;
        const stack = [start];
        let [left, top, right, bottom, count] = [Infinity, Infinity, 0, 0, 0];
        while (stack.length) {
            const { x, y } = stack.pop();
            count++;
            left = Math.min(left, x);
            top = Math.min(top, y);
            right = Math.max(right, x + step);
            bottom = Math.max(bottom, y + step);
            for (const [dx, dy] of [[step, 0], [-step, 0], [0, step], [0, -step]]) {
                const key = `${x + dx},${y + dy}`;
                if (free.has(key)) {
                    stack.push(free.get(key));
                    free.delete(key);
                }
            }
        }
        // Une case isolée n'est que l'arrondi d'un bord.
        if (count > 2) areas.push({ x: left, y: top, width: right - left, height: bottom - top });
    }
    return areas.sort((a, b) => b.width * b.height - a.width * a.height);
}

/** Survole bâtiments et boutons, et compare ce qui apparaît : infobulles, surbrillances. */
export async function checkHover({ games, comparer, report }) {
    const open = { screen: "game", scene: "factory", camera: CAMERA };
    const lists = await games.both(async game => {
        await game.open(open);
        const { elements } = await game.inspect();
        return elements.filter(e => onScreen(e, FULL_HD.width, FULL_HD.height));
    });
    const middle = e => [e.x + e.width / 2, e.y + e.height / 2];
    const buildings = HOVER_TARGETS.map(([label, ...tile]) => {
        const point = tileOnScreen(tile, CAMERA, FULL_HD);
        return { label, original: point, rust: point };
    });
    const buttons = matchElements(lists.original, lists.rust).pairs.map(({ original, port }) => ({
        label: `le bouton « ${original.text || original.name} »`,
        original: middle(original),
        rust: middle(port),
    }));
    const modes = [
        { id: "simple", title: "sans touche", key: null, targets: [...buildings, ...buttons] },
        { id: "alt", title: "avec Alt", key: "AltLeft", targets: buildings },
    ];
    for (const { id, title, key, targets } of modes) {
        report.log(`survols ${title}`);
        const file = (index, side) => `survol-${id}-${index}-${side}.png`;
        const changes = await games.both(async (game, side) => {
            await game.open(open);
            await game.play(600);
            if (key) await game.key(key, true);
            const hover = async (point, name) => {
                await game.move(...point);
                await game.shot(path.join(report.dir, name));
            };
            const rest = `survol-${id}-repos-${side}.png`;
            await hover(tileOnScreen(EMPTY_TILE, CAMERA, FULL_HD), rest);
            const found = [];
            for (const [index, target] of targets.entries()) {
                await hover(target[side], file(index, side));
                found.push(await reaction(comparer, rest, file(index, side)));
            }
            return found;
        });
        for (const [index, { label, original }] of targets.entries()) {
            const hover = {
                target: label,
                mode: title,
                original: changes.original[index],
                rust: changes.rust[index],
                files: [file(index, "original"), file(index, "rust")],
                position: original,
            };
            report.hovers.push(hover);
            const where = { name: `survol-${id}-${index}`, title: `Survol ${title}`, size: FULL_HD };
            if (onlyFirst(hover.original, hover.rust)) {
                report.find("infobulle", where, `survoler ${label} ne change rien`, { hover });
            } else if (onlyFirst(hover.rust, hover.original)) {
                report.find("infobulle", where, `survoler ${label} affiche quelque chose, pas l'original`, { hover });
            }
        }
    }
}

/**
 * Passe du clair au sombre et inversement sans relancer, et vérifie que l'écran est le
 * même qu'après un lancement direct dans ce thème (captures de `compareViews`).
 */
export async function checkThemeSwitch({ games, comparer, report, only }, { theme, size }) {
    const other = theme === "light" ? "dark" : "light";
    for (const view of VIEWS.filter(v => ["options", "usine"].includes(v.id))) {
        if (only && !only.includes(view.id)) continue;
        report.log(`passage au ${THEMES[theme]} : ${view.title}`);
        const name = `bascule-${view.id}-${theme}`;
        await games.both(async (game, side) => {
            await game.set({ theme: other });
            await game.open(view.open);
            await view.steps?.(game, size);
            await game.set({ theme });
            await game.shot(path.join(report.dir, `${name}-${side}.png`));
        });
        const direct = `${view.id}-${theme}-${size.width}x${size.height}`;
        const result = {};
        for (const side of ["original", "rust"]) {
            const { percent, differences } = await comparer.compare(
                `${direct}-${side}.png`,
                `${name}-${side}.png`
            );
            result[side] = { percent, differences };
        }
        report.switches.push({ name, direct, title: view.title, theme, ...result });
        if (result.rust.percent > result.original.percent + 0.05) {
            const where = { name, title: `${view.title}, passage au ${THEMES[theme]}`, size };
            report.find(
                "theme",
                where,
                `${result.rust.percent.toFixed(2)} % de l'image garde l'ancien thème (${result.original.percent.toFixed(2)} % dans l'original)`,
                { boxes: result.rust.differences.slice(0, 12) }
            );
        }
    }
}
