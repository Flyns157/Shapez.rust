// Rassemble les résultats et écrit `rapport.html`, lisible seul, et `rapport.json`.

import fs from "node:fs";
import path from "node:path";

const KINDS = {
    carte: "Zones où la souris n'atteint pas la carte",
    clic: "Clics sans effet",
    sensible: "Surface cliquable incomplète",
    infobulle: "Infobulles et surbrillances au survol",
    theme: "Changement de thème en cours de partie",
    taille: "Tailles différentes",
    position: "Places différentes",
    absent: "Éléments absents",
};

const escape = text =>
    String(text).replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

const section = (title, body) => `<details open><summary>${title}</summary>${body}</details>`;

/** Une ligne par élément et par écran : le même écart revient à chaque taille et thème. */
function elementTable(findings) {
    const rows = Map.groupBy(findings, f => `${f.screen}|${f.element}`);
    const lines = [...rows.values()].map(([first, ...others]) => {
        const where = first.title.slice(first.screen.length + 2);
        const more = others.length ? `, et ${others.length} de plus` : "";
        return `<tr><td>${escape(first.screen)}</td><td>${escape(first.element)}</td><td>${escape(first.text)}</td><td>${escape(where)}${more}</td></tr>`;
    });
    return `<table><tr><th>Écran</th><th>Élément</th><th>Shapez.rust</th><th>Constaté en</th></tr>${lines.join("")}</table>`;
}

export class Report {
    constructor(dir, { original, log }) {
        fs.rmSync(dir, { recursive: true, force: true });
        fs.mkdirSync(dir, { recursive: true });
        Object.assign(this, { dir, original, log });
        this.views = [];
        this.findings = [];
        this.elements = [];
        this.clicks = [];
        this.hovers = [];
        this.switches = [];
        this.reach = [];
    }

    /** Ajoute un constat de fonctionnement. */
    find(kind, { name, title, screen, size }, text, details) {
        this.findings.push({ kind, name, title, screen, size, text, ...details });
    }

    /** Écrit les deux fichiers et renvoie le chemin du HTML. */
    async write(comparer) {
        const { original, views, findings, elements, clicks, hovers, switches, reach } = this;
        const data = { original, views, findings, elements, clicks, hovers, switches, reach };
        fs.writeFileSync(path.join(this.dir, "rapport.json"), JSON.stringify(data, null, 1));
        const file = path.join(this.dir, "rapport.html");
        fs.writeFileSync(file, await this.#html(comparer));
        return file;
    }

    async #html(comparer) {
        const image = async (name, alt, options) =>
            `<figure><img loading="lazy" alt="${escape(alt)}" src="${await comparer.inline(name, options)}"><figcaption>${escape(alt)}</figcaption></figure>`;
        const pair = async (a, b, options) =>
            `<div class="pair">${await image(a, "Original", options)}${await image(b, "Shapez.rust", options)}</div>`;

        const sections = [];
        for (const [kind, title] of Object.entries(KINDS)) {
            const found = this.findings.filter(f => f.kind === kind);
            if (!found.length) continue;
            if (found[0].element) {
                sections.push(section(title, elementTable(found)));
                continue;
            }
            const items = [];
            for (const finding of found) {
                let proof = "";
                if (finding.hover) {
                    const [x, y] = finding.hover.position;
                    const crop = {
                        x: Math.min(1920 - 480, Math.max(0, x - 240)),
                        y: Math.min(1080 - 320, Math.max(0, y - 160)),
                        width: 480,
                        height: 320,
                    };
                    proof = await pair(...finding.hover.files, { crop });
                }
                items.push(
                    `<li><span class="where">${escape(finding.title)}, ${finding.size.width}×${finding.size.height}</span> ${escape(finding.text)}.${proof}</li>`
                );
            }
            let extra = "";
            for (const { name, title, step, blocked, through, placed } of kind === "carte" ? this.reach : []) {
                if (!blocked.length && !through.length) continue;
                const cells = (list, color) =>
                    list.map(c => `<rect x="${c.x}" y="${c.y}" width="${step}" height="${step}" fill="${color}"/>`);
                extra += `<h4>${escape(title)}</h4><div class="reach"><img alt="" src="${await comparer.inline(`${name}-rust.png`)}"><svg viewBox="0 0 1920 1080">${cells(blocked, "#e5383b88").join("")}${cells(through, "#2a6fdb88").join("")}</svg></div><p>En rouge : la carte répond dans l'original, pas dans Shapez.rust. En bleu : l'inverse.</p>`;
                if (placed) {
                    const [x, y] = placed.point;
                    const crop = { x: Math.max(0, x - 240), y: Math.min(760, y - 160), width: 480, height: 320 };
                    extra += `<p>Pose d'un convoyeur en (${x}, ${y}) :</p>${await pair(`${placed.name}-original.png`, `${placed.name}-rust.png`, { crop })}`;
                }
            }
            sections.push(section(`${title} (${found.length})`, `${extra}<ul>${items.join("")}</ul>`));
        }

        const views = [];
        const rows = [];
        for (const view of [...this.views].sort((a, b) => b.percent - a.percent)) {
            const worst = [...view.zones].sort((a, b) => b.percent - a.percent)[0];
            rows.push(
                `<tr><td><a href="#${view.name}">${escape(view.title)}</a></td><td>${view.percent.toFixed(1)} %</td><td>${escape(worst.name)} (${worst.percent.toFixed(0)} %)</td></tr>`
            );
            const crops = [];
            for (const [i, d] of view.differences.slice(0, 4).entries()) {
                const margin = 24;
                const x = Math.max(0, d.x - margin);
                const y = Math.max(0, d.y - margin);
                const crop = {
                    x,
                    y,
                    width: Math.min(view.size.width - x, d.width + 2 * margin),
                    height: Math.min(view.size.height - y, d.height + 2 * margin),
                };
                // Un écart étendu à tout l'écran se voit déjà au-dessus.
                if (crop.width * crop.height > 0.4 * view.size.width * view.size.height) continue;
                crops.push(
                    `<h4>Écart ${i + 1} : ${d.width}×${d.height} px en (${d.x}, ${d.y})</h4>${await pair(`${view.name}-original.png`, `${view.name}-rust.png`, { crop, maxWidth: 600 })}`
                );
            }
            const known = view.known
                ? `<h4>Écarts voulus, retirés de la comparaison</h4><ul>${view.known.map(t => `<li>${escape(t)}</li>`).join("")}</ul>${await pair(`${view.name}-original-entier.png`, `${view.name}-rust.png`)}`
                : "";
            views.push(
                `<details id="${view.name}"><summary>${escape(view.title)} : ${view.percent.toFixed(1)} % de l'image diffère</summary>${await pair(`${view.name}-original.png`, `${view.name}-rust.png`)}${await image(view.heatmap, "Écarts, du jaune (léger) au rouge (fort)")}${crops.join("")}${known}</details>`
            );
        }

        return `<!doctype html>
<html lang="fr"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Shapez.rust comparé à shapez.io</title>
<style>
:root { color-scheme: light dark; font: 16px/1.5 system-ui, sans-serif; }
body { max-width: 1200px; margin: 0 auto; padding: 24px 16px; }
h1 { font-size: 1.6rem; } h2 { margin-top: 2.5rem; } h4 { margin: 1.2rem 0 .3rem; }
summary { cursor: pointer; font-weight: 600; padding: .5rem 0; }
details { border-top: 1px solid #8885; }
.where { opacity: .7; } .where::after { content: " :"; }
.pair { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
figure { margin: .4rem 0; } img { max-width: 100%; display: block; } figcaption { font-size: .85rem; opacity: .75; }
.reach { position: relative; } .reach svg { position: absolute; inset: 0; width: 100%; height: 100%; }
table { border-collapse: collapse; } td, th { text-align: left; padding: .3rem 1.2rem .3rem 0; border-bottom: 1px solid #8883; }
@media (max-width: 600px) { .pair { grid-template-columns: 1fr; } }
</style>
<h1>Shapez.rust comparé à shapez.io ${escape(this.original.version)}</h1>
<p>Commit de l'original : ${escape(this.original.commit.slice(0, 8))}. Un pixel compte comme différent si aucun pixel de couleur proche n'existe à moins de 2 px dans l'autre image.</p>
<h2>Fonctionnement : ce qui réagit autrement</h2>
${sections.join("\n") || "<p>Aucun.</p>"}
<h2>Apparence : ${this.views.length} captures</h2>
<table><tr><th>Écran</th><th>Image différente</th><th>Zone la plus touchée</th></tr>${rows.join("")}</table>
${views.join("\n")}
</html>
`;
    }
}
