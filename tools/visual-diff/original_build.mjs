// Compile le jeu d'origine avec ses propres tâches gulp, dans une copie de travail : le
// clone de shapez.io n'est jamais modifié. La version compilée est celle de Steam.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

// La musique est laissée de côté : longue à encoder, et sans effet sur l'image.
const TASKS = [
    "localConfig.findOrCreate",
    "imgres.buildAtlas",
    "imgres.atlasToJson",
    "imgres.atlas",
    "imgres.copyImageResources",
    "imgres.copyNonImageResources",
    "translations.fullBuild",
    "sounds.sfx",
    "sounds.copy",
    "css.dev",
    "html.standalone-steam.dev",
    "js.standalone-steam.dev",
];

/** Version et commit du clone, pour le rapport. */
export function originalVersion(source) {
    return {
        version: fs.readFileSync(path.join(source, "version"), "utf8").trim(),
        commit: execFileSync("git", ["rev-parse", "HEAD"], { cwd: source, encoding: "utf8" }).trim(),
    };
}

/**
 * Compile `source` (clone git de shapez.io) dans `workDir`, sauf si le même commit y est
 * déjà compilé. Renvoie le dossier à servir.
 */
export function buildOriginal(source, workDir, log) {
    const { commit } = originalVersion(source);
    const stamp = path.join(workDir, "visual-diff-commit");
    const build = path.join(workDir, "build");
    if (fs.existsSync(stamp) && fs.readFileSync(stamp, "utf8") === commit) return build;

    log(`compilation du jeu d'origine (${commit.slice(0, 8)}), quelques minutes la première fois`);
    fs.rmSync(workDir, { recursive: true, force: true });
    fs.mkdirSync(workDir, { recursive: true });
    const run = (command, args, options = {}) => {
        const logFile = path.join(workDir, "visual-diff-build.log");
        const out = fs.openSync(logFile, "a");
        try {
            execFileSync(command, args, { cwd: workDir, stdio: ["ignore", out, out], ...options });
        } catch (e) {
            throw new Error(`${command} ${args.join(" ")} a échoué, voir ${logFile}`, { cause: e });
        } finally {
            fs.closeSync(out);
        }
    };
    const archive = path.join(workDir, "source.tar");
    execFileSync("git", ["archive", "--output", archive, "HEAD"], { cwd: source });
    run("tar", ["-xf", archive]);
    fs.rmSync(archive);
    // Les tâches gulp lisent le commit courant : la copie a besoin de son propre dépôt.
    run("git", ["init", "-q"]);
    const identity = ["-c", "user.name=visual-diff", "-c", "user.email=visual-diff@localhost"];
    run("git", [...identity, "commit", "-q", "--allow-empty", "-m", commit]);

    const gulp = path.join(workDir, "gulp");
    // Scripts d'installation inutiles ici (optimiseurs d'images, signature macOS).
    const install = ["install", "--frozen-lockfile", "--ignore-scripts", "--ignore-engines"];
    run("yarn", install);
    run("yarn", install, { cwd: gulp });
    fs.mkdirSync(build);
    run(process.execPath, [path.join(gulp, "node_modules/gulp/bin/gulp.js"), "--series", ...TASKS], {
        cwd: gulp,
        // webpack 4 utilise une empreinte retirée d'OpenSSL 3.
        env: { ...process.env, NODE_OPTIONS: "--openssl-legacy-provider" },
    });
    // gulp continue parfois après une erreur : on vérifie ce dont le jeu a besoin.
    for (const file of ["index.html", "bundle.js", "main.css", "res/atlas0_hq.png"]) {
        if (!fs.existsSync(path.join(build, file))) {
            throw new Error(`${file} manque : voir ${path.join(workDir, "visual-diff-build.log")}`);
        }
    }
    fs.writeFileSync(stamp, commit);
    return build;
}
