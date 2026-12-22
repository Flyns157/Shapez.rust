// Pilote le jeu d'origine dans Chromium. Mêmes commandes que `rust.mjs`.

import { serve } from "./browser.mjs";
import * as page from "./original_page.mjs";

const TIMEOUT = 20_000;
const STATES = {
    settings: "SettingsState",
    keybindings: "KeybindingsState",
    about: "AboutState",
    changelog: "ChangelogState",
    mods: "ModsState",
};

export class OriginalGame {
    /** Démarre le jeu compilé dans `build`, au menu principal. */
    static async start({ browser, build, width, height, settings }) {
        const game = new OriginalGame();
        game.server = await serve({ "/": build });
        game.context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1 });
        // Le jeu se passe du réseau (statistiques, promotions) : rien ne sort d'ici.
        const local = url => url.origin === game.server.origin;
        await game.context.route(url => !local(url), route => route.abort());
        game.tab = await game.context.newPage();
        game.parking = [width / 2, 8];
        game.errors = [];
        game.tab.on("pageerror", error => game.errors.push(error));
        await game.tab.addInitScript(page.prepare);
        await game.tab.goto(game.server.origin);
        await game.#waitForMenu();
        await game.tab.evaluate(page.writeSettings, { ...settings, autosaveInterval: "disabled" });
        return game;
    }

    async close() {
        await this.context.close();
        this.server.close();
    }

    async #waitForMenu() {
        await this.tab.waitForFunction(
            () => window.shapez?.GLOBAL_APP?.stateMgr?.getCurrentState()?.key === "MainMenuState",
            null,
            { timeout: TIMEOUT }
        );
    }

    async #enterGame(dump) {
        await this.tab.evaluate(page.openGame, dump);
        await this.tab.waitForFunction(page.gameIsRunning, null, { timeout: TIMEOUT });
    }

    /** Construit une scène : son état, et la même en fichier `.bin` pour Shapez.rust. */
    async buildScene(scene) {
        await this.#enterGame(null);
        const dump = await this.tab.evaluate(page.buildScene, scene);
        return { dump, save: await this.tab.evaluate(page.exportSave, dump) };
    }

    /** Repart du menu principal, puis ouvre l'écran demandé, la souris à l'écart. */
    async open({ screen, scene, camera }) {
        await this.tab.evaluate(page.deleteSavegames);
        await this.tab.reload();
        await this.#waitForMenu();
        if (screen === "game") {
            await this.#enterGame(this.scenes[scene].dump);
        } else if (screen !== "menu") {
            await this.tab.evaluate(page.openState, STATES[screen]);
        }
        await this.tab.waitForLoadState("networkidle");
        await this.tab.evaluate(() => document.fonts.ready.then(() => null));
        await this.tab.evaluate(page.freezeTime, camera);
        await this.move(...this.parking);
        if (this.errors.length) throw this.errors[0];
    }

    async move(x, y) {
        await this.tab.mouse.move(x, y);
    }

    async button(button, down) {
        await (down ? this.tab.mouse.down({ button }) : this.tab.mouse.up({ button }));
    }

    async key(code, down) {
        await (down ? this.tab.keyboard.down(code) : this.tab.keyboard.up(code));
    }

    async play(frames) {
        await this.tab.evaluate(page.play, frames);
    }

    async set(settings) {
        await this.tab.evaluate(page.changeSettings, settings);
        await this.play(2);
    }

    async resize(width, height) {
        await this.tab.setViewportSize({ width, height });
        // Le jeu ne regarde la taille de la fenêtre qu'une fois par seconde.
        await this.play(70);
    }

    async shot(path) {
        await this.tab.evaluate(page.settle);
        await this.tab.screenshot({ path, caret: "hide" });
        if (this.errors.length) throw this.errors[0];
    }

    /** Voir `original_page.mjs` ; tient jusqu'au prochain `open`. */
    async removeKnownGaps(gaps) {
        return this.tab.evaluate(page.removeKnownGaps, gaps);
    }

    async inspect() {
        await this.tab.evaluate(page.settle);
        return this.tab.evaluate(page.inspect);
    }

    async probe(points) {
        return this.tab.evaluate(page.probe, points);
    }
}
