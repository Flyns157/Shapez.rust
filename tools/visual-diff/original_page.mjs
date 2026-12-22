// Fonctions exécutées dans la page du jeu d'origine (Playwright les envoie sous forme de
// texte : elles ne peuvent rien utiliser de ce module). La version de développement du
// jeu expose ses classes dans `window.shapez` et la partie dans `window.globalRoot`.

/**
 * À exécuter avant le jeu.
 *
 * - Horloge pilotée : une fois `freeze()` appelé, `performance.now` et
 *   `requestAnimationFrame` n'avancent plus que par `step()`.
 * - Services d'Electron de la version Steam, sans mod ni DLC : les fichiers vont dans le
 *   `localStorage`.
 * - Éléments cliquables repérés par l'attribut `data-visual-diff`.
 */
export function prepare() {
    const now = performance.now.bind(performance);
    const raf = window.requestAnimationFrame.bind(window);
    let frozenAt = null;
    let queue = [];
    performance.now = () => frozenAt ?? now();
    window.requestAnimationFrame = callback => {
        if (frozenAt !== null) return queue.push(callback);
        // Une image demandée avant l'arrêt peut arriver après.
        return raf(() => (frozenAt !== null ? queue.push(callback) : callback(now())));
    };
    window.visualDiffClock = {
        /** Arrête le temps, une fois l'image déjà demandée au navigateur arrivée. */
        async freeze() {
            frozenAt ??= now();
            while (!queue.length) await new Promise(resolve => setTimeout(resolve, 5));
        },
        step(ms) {
            frozenAt += ms;
            const callbacks = queue;
            queue = [];
            for (const callback of callbacks) callback(frozenAt);
        },
    };

    // Astuces et graine de la partie toujours identiques.
    let seed = 1;
    Math.random = () => {
        seed = (seed * 48271) % 2147483647;
        return seed / 2147483647;
    };

    const files = {
        read: name => localStorage.getItem(name) ?? { error: "file_not_found" },
        write: (name, contents) => (localStorage.setItem(name, contents), contents),
        delete: name => localStorage.removeItem(name),
    };
    window.ipcRenderer = {
        async invoke(channel, argument) {
            if (channel === "fs-job") {
                return files[argument.type](`file:${argument.filename}`, argument.contents);
            }
            if (channel === "get-mods") return [];
            if (channel === "profanity-check") return argument;
            return false;
        },
        on() {},
        send() {},
    };
    window.open = () => null;

    let modules;
    Object.defineProperty(window, "shapez", {
        get: () => modules,
        set(value) {
            modules = value;
            const detector = value.ClickDetector.prototype;
            const bind = detector.internalBindTo;
            detector.internalBindTo = function (element) {
                element.setAttribute("data-visual-diff", "");
                return bind.call(this, element);
            };
        },
    });
}

export function currentScreen() {
    return window.shapez?.GLOBAL_APP?.stateMgr?.getCurrentState()?.key ?? null;
}

/** Oublie les parties enregistrées ; la page doit être rechargée ensuite. */
export function deleteSavegames() {
    for (const key of Object.keys(localStorage)) {
        if (key.startsWith("file:savegame")) localStorage.removeItem(key);
    }
}

/** Écrit les réglages ; la page doit être rechargée ensuite. */
export async function writeSettings(settings) {
    const { settings: stored } = window.shapez.GLOBAL_APP;
    Object.assign(stored.currentData.settings, settings);
    await stored.writeAsync();
}

/** Change des réglages en cours de route, comme l'écran des options. */
export function changeSettings(settings) {
    const { settings: stored } = window.shapez.GLOBAL_APP;
    for (const [id, value] of Object.entries(settings)) stored.updateSetting(id, value);
}

export function openState(state) {
    window.shapez.GLOBAL_APP.stateMgr.moveToState(state);
}

/** Ouvre une partie : nouvelle, ou celle de `dump`. */
export function openGame(dump) {
    const app = window.shapez.GLOBAL_APP;
    const savegame = app.savegameMgr.createNewSavegame();
    if (dump) savegame.currentData.dump = dump;
    app.stateMgr.moveToState("InGameState", { savegame });
}

/** Partie entièrement chargée, écran de chargement retiré. */
export function gameIsRunning() {
    return Boolean(
        window.globalRoot?.gameInitialized &&
            window.shapez.GLOBAL_APP.stateMgr.getCurrentState().stage === "s10_gameRunning" &&
            !document.querySelector(".gameLoadingOverlay")
    );
}

/**
 * Construit la scène dans la partie ouverte et renvoie son état, remis à l'instant zéro.
 * Les bâtiments passent par le code du jeu, qui choisit les virages des convoyeurs.
 */
export function buildScene(scene) {
    const { shapez, globalRoot: root } = window;
    const { gMetaBuildingRegistry, Vector, SavegameSerializer } = shapez;
    for (const { building, variant = "default", x, y, rotation = 0 } of scene.buildings) {
        const meta = gMetaBuildingRegistry.findById(building);
        const tile = new Vector(x, y);
        const layer = meta.getLayer();
        const best = meta.computeOptimalDirectionAndRotationVariantAtTile({
            root,
            tile,
            rotation,
            variant,
            layer,
        });
        const entity = root.logic.tryPlaceBuilding({
            origin: tile,
            rotation: best.rotation,
            rotationVariant: best.rotationVariant,
            originalRotation: rotation,
            variant,
            building: meta,
        });
        if (!entity) throw new Error(`impossible de poser ${building} en ${x}, ${y}`);
    }

    const goals = root.hubGoals;
    goals.level = scene.level;
    goals.gainedRewards = {};
    for (const { reward } of root.gameMode.getLevelDefinitions().slice(0, scene.level - 1)) {
        goals.gainedRewards[reward] = (goals.gainedRewards[reward] || 0) + 1;
    }
    goals.storedShapes = { ...scene.stored };
    goals.computeNextGoal();

    const dump = new SavegameSerializer().generateDumpFromGameRoot(root);
    dump.map.seed = scene.seed;
    dump.time.timeSeconds = 0;
    dump.time.realtimeSeconds = 0;
    return JSON.parse(JSON.stringify(dump));
}

/** Fichier `.bin` que le jeu d'origine exporterait pour `dump`. */
export function exportSave(dump) {
    const { ReadWriteProxy, Savegame } = window.shapez;
    return ReadWriteProxy.serializeObject({
        version: Savegame.getCurrentVersion(),
        dump,
        stats: { failedMam: false, trashedCount: 0, usedInverseRotater: false },
        lastUpdate: 1600000000000,
        mods: [],
    });
}

/** Arrête le temps, à l'instant zéro pour une partie, et pose la caméra. */
export async function freezeTime(view) {
    const { globalRoot: root, visualDiffClock: clock } = window;
    await clock.freeze();
    // Écoule le temps passé depuis la dernière image.
    clock.step(0);
    if (root && view) {
        root.time.timeSeconds = 0;
        root.time.realtimeAdjust = -performance.now() / 1000;
        root.camera.center = new window.shapez.Vector(view.x, view.y).multiplyScalar(32);
        root.camera.zoomLevel = view.zoom;
        root.camera.desiredCenter = null;
        root.camera.desiredZoom = null;
    }
}

/** Joue `frames` images ; en partie, hors pause, chacune vaut exactement un tick. */
export function play(frames) {
    const { globalRoot: root, visualDiffClock: clock } = window;
    const ticks = () => (root?.time ? Math.round(root.time.timeSeconds * 60) : 0);
    for (let i = 0; i < frames; ++i) {
        const before = ticks();
        // Un peu d'avance, pour que les arrondis ne retardent jamais un tick.
        if (root?.time) root.time.logicTimeBudget = 0.01;
        clock.step(1000 / 60);
        const played = ticks() - before;
        const expected = root?.hud && !root.hud.shouldPauseGame() ? 1 : 0;
        if (played !== expected) throw new Error(`${played} ticks en une image`);
    }
}

/**
 * Redessine sans faire avancer le temps, puis cale les animations CSS et vidéos : celles
 * qui ont une fin sont terminées, les autres reviennent au début. Une image GIF (tutoriel)
 * est remplacée par sa première vue.
 */
export async function settle() {
    for (let i = 0; i < 4; ++i) {
        window.visualDiffClock.step(0);
        await new Promise(resolve => setTimeout(resolve, 30));
    }
    for (const animation of document.getAnimations()) {
        if (Number.isFinite(animation.effect.getComputedTiming().endTime)) {
            animation.finish();
        } else {
            animation.pause();
            animation.currentTime = 0;
        }
    }
    for (const video of document.querySelectorAll("video")) {
        video.pause();
        video.currentTime = 0;
    }
    for (const element of document.querySelectorAll("[style*='.gif']")) {
        const image = new Image();
        image.src = element.style.backgroundImage.slice(5, -2);
        await image.decode();
        const canvas = document.createElement("canvas");
        canvas.width = image.width;
        canvas.height = image.height;
        canvas.getContext("2d").drawImage(image, 0, 0);
        element.style.backgroundImage = `url("${canvas.toDataURL()}")`;
    }
}

/** Éléments cliquables affichés : ceux que le jeu écoute, et les liens et champs. */
export function inspect() {
    const found = document.querySelectorAll("[data-visual-diff], button, a, input");
    const elements = [];
    for (const [id, element] of [...found].entries()) {
        element.visualDiffId = id;
        const box = element.getBoundingClientRect();
        const style = getComputedStyle(element);
        if (!box.width || !box.height || style.visibility === "hidden") continue;
        // Le titre d'un écran réagit comme le bouton de retour qu'il contient.
        if (element.tagName === "H1") continue;
        const building = element.closest("[data-id]")?.dataset.id;
        // Classes qui ne disent pas de quel élément il s'agit.
        const vague = ["styledButton", "button", "value", "disabled", "animEven", "animOdd"];
        const classes = [...element.classList].filter(name => !vague.includes(name)).join(" ");
        elements.push({
            id,
            text: element.innerText.trim().replace(/\s+/g, " "),
            name: building || element.getAttribute("aria-label") || classes,
            x: box.x,
            y: box.y,
            width: box.width,
            height: box.height,
        });
    }
    return { state: window.shapez.GLOBAL_APP.stateMgr.getCurrentState().key, elements };
}

/** Pour chaque point, les éléments d'`inspect` sous le curseur, et si la carte y répond. */
export function probe(points) {
    return points.map(([x, y]) => {
        const elements = [];
        const top = document.elementFromPoint(x, y);
        for (let element = top; element; element = element.parentElement) {
            if (element.visualDiffId !== undefined) elements.push(element.visualDiffId);
        }
        // Poser un bâtiment et déplacer la carte partent du même élément.
        const map = top?.id === "ingame_Canvas";
        return { elements, map, pan: map };
    });
}

/**
 * Retire de l'écran ce que le portage ne reprend pas (`hide`, sélecteurs CSS) et renvoie
 * la place de ce qu'il a remplacé (`mask`), à ne pas comparer. `keepWidth` garde sa largeur.
 */
export function removeKnownGaps({ hide, keepWidth, mask }) {
    const { width } = document.querySelector(keepWidth).getBoundingClientRect();
    const style = document.createElement("style");
    style.textContent = `${hide} { display: none !important; }
        ${keepWidth} { width: ${width}px !important; justify-self: center; }`;
    document.head.append(style);
    document.querySelector(".mainWrapper").dataset.columns = "1";
    return [...document.querySelectorAll(mask)].map(element => {
        const { x, y, width, height } = element.getBoundingClientRect();
        return { x, y, width, height };
    });
}
