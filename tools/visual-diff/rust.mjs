// Pilote Shapez.rust, compilé avec la feature `capture`, par son entrée et sa sortie
// standard (`crates/shapez_game/src/capture.rs`). Mêmes commandes que `original.mjs`.

import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import readline from "node:readline";

const TIMEOUT = 60_000;
const REPLY = "@capture ";

/** Compile le jeu et renvoie l'exécutable. */
export function buildRust(repo, log) {
    log("compilation de Shapez.rust");
    if (!fs.existsSync(path.join(repo, "assets/sprites"))) {
        throw new Error("assets absents : lancez d'abord `cargo xtask import-assets --fonts`");
    }
    execFileSync("cargo", ["build", "-p", "shapez_game", "--features", "capture"], {
        cwd: repo,
        stdio: "inherit",
        env: { ...process.env, SHAPEZ_EMBED_ASSETS: "0" },
    });
    const target = process.env.CARGO_TARGET_DIR ?? path.join(repo, "target");
    return path.join(target, "debug", process.platform === "win32" ? "shapez_game.exe" : "shapez_game");
}

/** Écran virtuel, pour une machine sans affichage (serveur, conteneur). */
async function startXvfb() {
    const xvfb = spawn("Xvfb", ["-displayfd", "3", "-screen", "0", "3840x2160x24", "-nolisten", "tcp"], {
        stdio: ["ignore", "ignore", "ignore", "pipe"],
    });
    const number = await new Promise((resolve, reject) => {
        xvfb.on("error", reject);
        xvfb.on("exit", () => reject(new Error("Xvfb s'est arrêté")));
        xvfb.stdio[3].once("data", data => resolve(String(data).trim()));
    });
    return { display: `:${number}`, stop: () => xvfb.kill() };
}

export class RustGame {
    /** Démarre le jeu ; `dir` reçoit ses réglages, ses sauvegardes et son journal. */
    static async start({ executable, repo, dir, width, height, settings }) {
        const game = new RustGame();
        game.dir = dir;
        game.parking = [width / 2, 8];
        fs.rmSync(dir, { recursive: true, force: true });
        fs.mkdirSync(dir, { recursive: true });
        const settingsFile = path.join(dir, "settings.json");
        fs.writeFileSync(settingsFile, JSON.stringify({ ...settings, autosaveInterval: "disabled" }));
        const env = {
            ...process.env,
            SHAPEZ_CAPTURE: `${width}x${height}`,
            SHAPEZ_SETTINGS: settingsFile,
            SHAPEZ_SAVE_DIR: path.join(dir, "saves"),
            SHAPEZ_ASSETS: path.join(repo, "assets"),
        };
        delete env.SHAPEZ_LANG;
        if (process.platform === "linux" && !env.DISPLAY && !env.WAYLAND_DISPLAY) {
            game.screen = await startXvfb();
            env.DISPLAY = game.screen.display;
        }
        const log = fs.createWriteStream(path.join(dir, "jeu.log"));
        game.process = spawn(executable, [], { env, stdio: ["pipe", "pipe", "pipe"] });
        game.process.stdin.on("error", () => {});
        game.process.stderr.pipe(log, { end: false });
        game.exited = new Promise(resolve => game.process.on("exit", resolve));
        game.answers = [];
        game.waiting = null;
        readline.createInterface({ input: game.process.stdout }).on("line", line => {
            if (!line.startsWith(REPLY)) {
                log.write(`${line}\n`);
                return;
            }
            const answer = JSON.parse(line.slice(REPLY.length));
            if (game.waiting) game.waiting(answer);
            else game.answers.push(answer);
        });
        await game.#answer("démarrage");
        return game;
    }

    async close() {
        this.process.stdin.end();
        const timer = setTimeout(() => this.process.kill(), 5000);
        await this.exited;
        clearTimeout(timer);
        this.screen?.stop();
    }

    async #answer(what) {
        let answer = this.answers.shift();
        if (!answer) {
            let timer;
            const failure = reason => ({ error: `${reason}, voir ${path.join(this.dir, "jeu.log")}` });
            answer = await Promise.race([
                new Promise(resolve => (this.waiting = resolve)),
                this.exited.then(code => failure(`le jeu s'est arrêté (code ${code})`)),
                new Promise(resolve => {
                    timer = setTimeout(() => resolve(failure("pas de réponse")), TIMEOUT);
                }),
            ]);
            clearTimeout(timer);
            this.waiting = null;
        }
        if (answer.error) throw new Error(`Shapez.rust, ${what} : ${answer.error}`);
        return answer;
    }

    #send(command) {
        this.process.stdin.write(`${JSON.stringify(command)}\n`);
        return this.#answer(command.do);
    }

    /** Repart du menu principal, puis ouvre l'écran demandé, la souris à l'écart. */
    async open({ screen, scene, camera }) {
        let save;
        if (scene) {
            save = path.join(this.dir, "scene.bin");
            fs.writeFileSync(save, this.scenes[scene].save);
        }
        const open = () => this.#send({ do: "open", screen, save, camera });
        await open();
        // Quitter une partie l'enregistre : le menu ne doit pas la proposer.
        const saves = path.join(this.dir, "saves");
        if (screen === "menu" && fs.existsSync(saves) && fs.readdirSync(saves).length) {
            fs.rmSync(saves, { recursive: true });
            await open();
        }
        await this.move(...this.parking);
    }

    async move(x, y) {
        await this.#send({ do: "move", x, y });
    }

    async button(button, down) {
        await this.#send({ do: "button", button, down });
    }

    async key(code, down) {
        await this.#send({ do: "key", code, down });
    }

    async play(frames) {
        await this.#send({ do: "play", frames });
    }

    async set(settings) {
        await this.#send({ do: "set", settings });
    }

    async resize(width, height) {
        await this.#send({ do: "resize", width, height });
    }

    async shot(file) {
        await this.#send({ do: "shot", path: file });
    }

    async inspect() {
        return this.#send({ do: "inspect" });
    }

    async probe(points) {
        return (await this.#send({ do: "probe", points })).hits;
    }
}
