// Compare Shapez.rust au jeu d'origine et écrit un rapport. Voir README.md.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { launchBrowser } from "./browser.mjs";
import * as checks from "./checks.mjs";
import { Comparer } from "./comparer.mjs";
import { OriginalGame } from "./original.mjs";
import { buildOriginal, originalVersion } from "./original_build.mjs";
import { Report } from "./report.mjs";
import { buildRust, RustGame } from "./rust.mjs";
import { SCENES } from "./scenes.mjs";

const { values: options } = parseArgs({
    options: {
        only: { type: "string", multiple: true },
        views: { type: "string" },
        sizes: { type: "string" },
        executable: { type: "string" },
        help: { type: "boolean", short: "h" },
    },
});
if (options.help) {
    console.log(`usage : node tools/visual-diff/run.mjs [options]
  --only <contrôle>      views, theme, clicks, map ou hover ; répétable
  --views <ids>          écrans à comparer, séparés par des virgules (menu,usine…)
  --sizes <tailles>      tailles de fenêtre des écrans, séparées par des virgules (1920x1080…)
  --executable <chemin>  Shapez.rust déjà compilé avec la feature « capture »`);
    process.exit(0);
}
const wanted = name => !options.only || options.only.includes(name);

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const source = path.resolve(process.env.SHAPEZ_JS_ROOT ?? path.join(repo, "../shapez.io"));
const work = path.join(process.env.CARGO_TARGET_DIR ?? path.join(repo, "target"), "visual-diff");
const started = Date.now();
const log = message => console.log(`${Math.round((Date.now() - started) / 1000)} s`.padStart(6), message);

if (!fs.existsSync(path.join(source, "src/js"))) {
    throw new Error(`jeu d'origine introuvable dans ${source} (variable SHAPEZ_JS_ROOT)`);
}
const build = buildOriginal(source, path.join(work, "original"), log);
const executable = options.executable ? path.resolve(options.executable) : buildRust(repo, log);

const report = new Report(path.join(work, "report"), {
    original: originalVersion(source),
    log,
});
const browser = await launchBrowser();
const comparer = await Comparer.start(browser, report.dir);

/** Lance les deux jeux, joue `run` avec, puis les ferme. */
async function withGames({ theme, size }, run) {
    // Shapez.rust s'ouvre en fenêtre, le jeu d'origine en plein écran.
    const settings = { language: "fr", theme, fullscreen: false };
    const [original, rust] = await Promise.all([
        OriginalGame.start({ browser, build, ...size, settings }),
        RustGame.start({ executable, repo, dir: path.join(work, "rust"), ...size, settings }),
    ]);
    original.scenes = rust.scenes = scenes;
    const games = {
        async both(play) {
            const [a, b] = await Promise.all([play(original, "original"), play(rust, "rust")]);
            return { original: a, rust: b };
        },
    };
    try {
        await run({ games, comparer, report, only: options.views?.split(",") });
    } finally {
        await Promise.all([original.close(), rust.close()]);
    }
}

const scenes = {};
try {
    log("construction des scènes");
    for (const [name, scene] of Object.entries(SCENES)) {
        const builder = await OriginalGame.start({
            browser,
            build,
            width: 1280,
            height: 720,
            settings: {},
        });
        scenes[name] = await builder.buildScene(scene);
        await builder.close();
    }
    for (const variant of checks.VARIANTS) {
        const { width, height } = variant.size;
        if (options.sizes && !options.sizes.split(",").includes(`${width}x${height}`)) continue;
        const fullHd = width === 1920;
        if (!wanted("views") && !(fullHd && wanted("theme"))) continue;
        await withGames(variant, async context => {
            await checks.compareViews(context, variant);
            // Compare aux captures du même thème, qui viennent d'être faites.
            if (fullHd && wanted("theme")) await checks.checkThemeSwitch(context, variant);
        });
    }
    const light = checks.VARIANTS[0];
    if (wanted("clicks")) await withGames(light, checks.checkClicks);
    if (wanted("map")) await withGames(light, checks.checkMapReach);
    if (wanted("hover")) await withGames(light, checks.checkHover);
} finally {
    log(`rapport : ${await report.write(comparer)}`);
    await comparer.close();
    await browser.close();
}
