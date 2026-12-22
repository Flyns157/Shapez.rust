import assert from "node:assert/strict";
import test from "node:test";

import { differenceMap, findDifferences, zoneScores } from "./compare.mjs";

const W = 60;
const H = 40;

function image(background, ...rects) {
    const data = new Uint8ClampedArray(W * H * 4);
    for (let y = 0; y < H; ++y) {
        for (let x = 0; x < W; ++x) {
            const rect = rects.findLast(r => x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h);
            data.set([...(rect?.color ?? background), 255], (y * W + x) * 4);
        }
    }
    return data;
}
const WHITE = [255, 255, 255];
const RED = [255, 0, 0];
const square = (x, y, color = RED) => ({ x, y, w: 12, h: 12, color });
const count = map => map.reduce((n, d) => n + (d > 0), 0);

test("deux images identiques n'ont aucun écart", () => {
    const a = image(WHITE, square(10, 10));
    assert.equal(count(differenceMap(a, a, W, H)), 0);
});

test("un décalage de deux pixels et une nuance invisible sont acceptés", () => {
    const a = image(WHITE, square(10, 10));
    assert.equal(count(differenceMap(a, image(WHITE, square(12, 11)), W, H)), 0);
    assert.equal(count(differenceMap(a, image([252, 252, 253], square(10, 10)), W, H)), 0);
    assert.ok(count(differenceMap(a, image(WHITE, square(15, 10)), W, H)) > 0);
});

test("ce qui manque et ce qui est en trop comptent autant", () => {
    const empty = image(WHITE);
    const full = image(WHITE, square(12, 12));
    assert.equal(count(differenceMap(full, empty, W, H)), 144);
    assert.equal(count(differenceMap(empty, full, W, H)), 144);
});

test("les zones ignorées ne comptent pas", () => {
    const ignore = [{ x: 0, y: 0, width: 30, height: 40 }];
    const map = differenceMap(image(WHITE), image(WHITE, square(10, 10)), W, H, ignore);
    assert.equal(count(map), 0);
});

test("chaque pixel compte dans une seule zone", () => {
    const map = differenceMap(image(WHITE), image(WHITE, square(12, 12)), W, H);
    const zones = [
        { name: "a", x: 0, y: 0, width: 24, height: 24 },
        { name: "b", x: 0, y: 0, width: 60, height: 24 },
    ];
    const [a, b, rest] = zoneScores(map, W, H, zones, "reste");
    assert.equal(a.different, 144);
    assert.equal(a.percent, 25);
    assert.deepEqual([b.pixels, b.different], [36 * 24, 0]);
    assert.deepEqual([rest.name, rest.pixels], ["reste", 60 * 16]);
});

test("les écarts séparés sont listés du plus gros au plus petit", () => {
    const small = { x: 0, y: 0, w: 6, h: 6, color: RED };
    const map = differenceMap(image(WHITE), image(WHITE, small, square(36, 24)), W, H);
    const found = findDifferences(map, W, H);
    assert.equal(found.length, 2);
    assert.deepEqual([found[0].x, found[0].y, found[0].width, found[0].pixels], [36, 24, 12, 144]);
    assert.deepEqual([found[1].x, found[1].y, found[1].pixels], [0, 0, 36]);
});
