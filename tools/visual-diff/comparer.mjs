// Compare des captures dans un onglet de Chromium, qui lit et écrit les images.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { serve } from "./browser.mjs";

export class Comparer {
    static async start(browser, dir) {
        const comparer = new Comparer();
        comparer.dir = dir;
        comparer.server = await serve({ "/": path.dirname(fileURLToPath(import.meta.url)), "/images/": dir });
        comparer.tab = await browser.newPage();
        // N'importe quelle page de cette origine convient, même introuvable.
        await comparer.tab.goto(`${comparer.server.origin}/compare`);
        return comparer;
    }

    async close() {
        await this.tab.close();
        this.server.close();
    }

    /** Image de `dir` (ou son rectangle `crop`) en WebP, en `data:`, réduite à `maxWidth`. */
    async inline(name, { crop, maxWidth = 1100 } = {}) {
        return this.tab.evaluate(
            async ({ name, crop, maxWidth }) => {
                const response = await fetch(`/images/${name}`);
                const image = await createImageBitmap(await response.blob());
                const { x, y, width, height } = crop ?? { x: 0, y: 0, width: image.width, height: image.height };
                const scale = Math.min(1, maxWidth / width);
                const canvas = document.createElement("canvas");
                canvas.width = Math.round(width * scale);
                canvas.height = Math.round(height * scale);
                const context = canvas.getContext("2d");
                context.imageSmoothingQuality = "high";
                context.drawImage(image, x, y, width, height, 0, 0, canvas.width, canvas.height);
                return canvas.toDataURL("image/webp", 0.82);
            },
            { name, crop, maxWidth }
        );
    }

    /**
     * Compare deux captures de `dir`. Renvoie les écarts et les scores par zone, et
     * écrit la carte des écarts dans `heatmap` si elle est demandée.
     */
    async compare(original, port, { ignore = [], heatmap } = {}) {
        const result = await this.tab.evaluate(
            async ({ original, port, ignore, heatmap }) => {
                const m = await import("/compare.mjs");
                const canvas = document.createElement("canvas");
                const context = canvas.getContext("2d", { willReadFrequently: true });
                const read = async name => {
                    const response = await fetch(`/images/${name}`);
                    const image = await createImageBitmap(await response.blob());
                    canvas.width = image.width;
                    canvas.height = image.height;
                    context.drawImage(image, 0, 0);
                    return context.getImageData(0, 0, image.width, image.height);
                };
                const a = await read(original);
                const b = await read(port);
                if (a.width !== b.width || a.height !== b.height) {
                    throw new Error(`tailles différentes : ${a.width}×${a.height} et ${b.width}×${b.height}`);
                }
                const { width, height } = a;
                const map = m.differenceMap(a.data, b.data, width, height, ignore);
                const names = ["en haut", "au milieu", "en bas"].flatMap(row =>
                    ["à gauche", "au centre", "à droite"].map(column => `${row} ${column}`)
                );
                const zones = names.slice(0, 8).map((name, i) => ({
                    name,
                    x: ((i % 3) * width) / 3,
                    y: (Math.floor(i / 3) * height) / 3,
                    width: width / 3,
                    height: height / 3,
                }));
                let image = null;
                if (heatmap) {
                    context.putImageData(new ImageData(m.heatmap(a.data, map), width, height), 0, 0);
                    image = canvas.toDataURL("image/png").split(",")[1];
                }
                const scores = m.zoneScores(map, width, height, zones, names[8], ignore);
                const sum = key => scores.reduce((n, s) => n + s[key], 0);
                return {
                    percent: (100 * sum("different")) / sum("pixels"),
                    zones: scores,
                    differences: m.findDifferences(map, width, height),
                    image,
                };
            },
            { original, port, ignore, heatmap: Boolean(heatmap) }
        );
        const { image, ...rest } = result;
        if (heatmap) fs.writeFileSync(path.join(this.dir, heatmap), Buffer.from(image, "base64"));
        return rest;
    }
}
