// Chromium et petit serveur de fichiers : servent au jeu d'origine et à la comparaison.

import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";

// `require` trouve aussi une installation globale de Playwright, pas `import`.
const { chromium } = createRequire(import.meta.url)("playwright");

const TYPES = {
    ".css": "text/css; charset=utf-8",
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".mjs": "text/javascript; charset=utf-8",
    ".mp3": "audio/mpeg",
    ".png": "image/png",
    ".svg": "image/svg+xml",
    ".woff2": "font/woff2",
};

/** Erreur 404 avec un corps : sans lui, Chromium refuse d'ouvrir la page. */
const notFound = response => response.writeHead(404, { "content-type": "text/plain" }).end("introuvable");

/** Sert des dossiers sur un port libre de la machine : `{ "/": dossier, "/out/": … }`. */
export async function serve(folders) {
    const prefixes = Object.keys(folders).sort((a, b) => b.length - a.length);
    const server = http.createServer((request, response) => {
        const url = decodeURIComponent(new URL(request.url, "http://localhost").pathname);
        const prefix = prefixes.find(p => url.startsWith(p));
        const root = prefix && path.resolve(folders[prefix]);
        const file = root && path.join(root, url.slice(prefix.length) || "index.html");
        if (!file?.startsWith(root + path.sep)) {
            notFound(response);
            return;
        }
        fs.readFile(file, (error, data) => {
            if (error) {
                notFound(response);
            } else {
                const type = TYPES[path.extname(file)] ?? "application/octet-stream";
                response.writeHead(200, { "content-type": type }).end(data);
            }
        });
    });
    await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
    return { origin: `http://localhost:${server.address().port}`, close: () => server.close() };
}

/** Lance Chromium ; `CHROMIUM` désigne un autre exécutable que celui de Playwright. */
export function launchBrowser() {
    return chromium.launch({ executablePath: process.env.CHROMIUM || undefined });
}
