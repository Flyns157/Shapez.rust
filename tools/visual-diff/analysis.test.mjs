import assert from "node:assert/strict";
import test from "node:test";

import { coverage, gridInside, matchElements, similarity } from "./analysis.mjs";
import { belts } from "./scenes.mjs";

const element = (text, x, y, width = 100, height = 40) => ({ text, x, y, width, height });

test("un élément se retrouve par son texte, même déplacé", () => {
    const play = element("JOUER", 0, 0);
    const moved = element("Jouer", 600, 300);
    const { pairs, missing, extra } = matchElements([play], [element("Mods", 0, 0), moved]);
    assert.equal(pairs[0].port, moved);
    assert.deepEqual([missing.length, extra.length], [0, 1]);
});

test("sans texte, un élément se retrouve par sa place", () => {
    const icon = element("", 10, 10, 40, 40);
    const near = element("", 14, 12, 36, 36);
    const { pairs, missing } = matchElements([icon, element("", 500, 0)], [element("", 900, 0), near]);
    assert.equal(pairs.length, 1);
    assert.equal(pairs[0].port, near);
    assert.equal(missing.length, 1);
});

test("deux rectangles identiques se recouvrent entièrement", () => {
    assert.equal(similarity(element("", 0, 0), element("", 0, 0)), 1);
    assert.equal(similarity(element("", 0, 0), element("", 100, 0)), 0);
});

test("sans texte ni place commune, l'ordre dans la colonne décide", () => {
    const toggles = [element("", 1700, 600, 80, 40), element("", 1700, 780, 80, 40)];
    const slider = element("", 1700, 100, 400, 20);
    const port = [element("", 1770, 550, 66, 35), slider, element("", 1770, 430, 66, 35)];
    const { pairs, extra } = matchElements(toggles, port);
    assert.deepEqual(pairs.map(p => p.port), [port[2], port[0]]);
    assert.deepEqual(extra, [slider]);
});

test("la zone sensible est mesurée dans un bouton rond, sans ses coins", () => {
    const points = gridInside(element("", 0, 0, 100, 100));
    assert.equal(points.length, 15);
    assert.ok(points.every(([x, y]) => Math.hypot(x - 50, y - 50) < 50));
    const hits = points.map((_, i) => ({ elements: i < 5 ? [7] : [] }));
    assert.equal(coverage(hits, 7), 1 / 3);
});

test("une ligne de convoyeurs tourne dans les coins", () => {
    const line = belts([0, 0], [2, 0], [2, 1]);
    assert.deepEqual(
        line.map(b => [b.x, b.y, b.rotation]),
        [[0, 0, 90], [1, 0, 90], [2, 0, 180], [2, 1, 180]]
    );
});
