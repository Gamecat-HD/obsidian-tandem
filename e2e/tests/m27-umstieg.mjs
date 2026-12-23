// Umstieg von 0.10.2 mit vorhandenen Daten: Server und Plugin werden ausgetauscht, während ein Gerät offline Geändertes hat.
// Braucht die alten Builds: TANDEM_OLD_PLUGIN_DIR (main.js, manifest.json, styles.css) und TANDEM_OLD_BIN.
import { cp } from "node:fs/promises";
import { join } from "node:path";
import { check, client, idle, ROOT, sleep, waitFor } from "../lib.mjs";
import { BIN, startRustServer } from "../rust-server.mjs";

const N = 60;
const { TANDEM_OLD_PLUGIN_DIR: OLD, TANDEM_OLD_BIN: OLD_BIN } = process.env;

export default async function () {
	if (!OLD || !OLD_BIN) return console.log("  – übersprungen (TANDEM_OLD_PLUGIN_DIR und TANDEM_OLD_BIN fehlen)");
	const server = await startRustServer({ bin: OLD_BIN });
	const a = await client(server, "alice", { device: "A", pluginFrom: OLD });
	const b = await client(server, "bob", { device: "B", pluginFrom: OLD });
	const all = (h) =>
		h.evaluate(async () => Object.fromEntries(await Promise.all(app.vault.getMarkdownFiles().filter((f) => f.path.startsWith("Alt/")).map(async (f) => [f.path, await app.vault.read(f)]))));
	const edit = (h, from, to, find, put) =>
		h.evaluate(async (from, to, find, put) => {
			for (let i = from; i < to; i++) await app.vault.process(app.vault.getFileByPath(`Alt/${i}.md`), (t) => t.replace(find, put));
		}, from, to, find, put);
	const off = (h) => h.evaluate(() => app.plugins.disablePlugin("tandem"));
	const on = async (h) => {
		for (const f of ["main.js", "manifest.json", "styles.css"]) await cp(join(ROOT, "plugin", f), join(h.vault, ".obsidian/plugins/tandem", f));
		// Genau wie der Update-Knopf in 0.10.2: Obsidian hat noch die alte Versionsnummer gemerkt.
		await h.evaluate(() => app.plugins.enablePlugin("tandem"));
		await waitFor(() => h.evaluate(() => app.plugins.plugins.tandem?.conn?.status === "online"), { what: "wieder online" });
	};
	try {
		const want = {};
		for (let i = 0; i < N; i++) want[`Alt/${i}.md`] = `Kopf ${i}\n\nMitte\n\nEnde\n`;
		// Ab 40 legt B an: Notizen, die A nie selbst bearbeitet hat, erkennt lokal nichts als unvollständig.
		const create = (h, from, to) =>
			h.evaluate(async (files) => {
				if (!app.vault.getFolderByPath("Alt")) await app.vault.createFolder("Alt");
				for (const [p, t] of files) await app.vault.create(p, t);
			}, Object.entries(want).slice(from, to));
		const same = async (h) => JSON.stringify(Object.entries(await all(h)).sort()) === JSON.stringify(Object.entries(want).sort());
		await create(a, 0, 40);
		await waitFor(() => b.evaluate(() => app.vault.getMarkdownFiles().filter((f) => f.path.startsWith("Alt/")).length === 40), { what: "Notizen bei B" });
		await create(b, 40, N);
		for (const h of [a, b]) await waitFor(() => same(h), { what: "alle Notizen auf beiden Geräten" });
		await sleep(4500);

		// A wird mitten im Nachholen fremder Änderungen hart beendet: Die Nummer ist gespeichert, die Änderungen sind es nicht.
		await a.evaluate(() => app.plugins.plugins.tandem.conn.stop());
		await edit(b, 45, 58, "Ende", "Ende (B, verpasst)");
		for (let i = 45; i < 58; i++) want[`Alt/${i}.md`] = want[`Alt/${i}.md`].replace("Ende", "Ende (B, verpasst)");
		await sleep(2000);
		await a.evaluate(() => {
			window.__alt = true;
			const put = IDBObjectStore.prototype.put;
			IDBObjectStore.prototype.put = function (v, k) {
				const r = put.call(this, v, k);
				if (String(k).startsWith("seq:")) this.transaction.addEventListener("complete", () => location.reload());
				return r;
			};
			void app.plugins.plugins.tandem.conn.start();
		});
		await waitFor(() => a.evaluate(() => !window.__alt && app.plugins.plugins.tandem?.conn?.status === "online"), { what: "A nach dem Absturz" });
		await sleep(3000);
		await idle(a);
		const lost = Object.entries(await all(a)).filter(([p, t]) => t !== want[p]).length;
		console.log(`  – nach dem Absturz fehlen A mit 0.10.2 ${lost} von 13 Änderungen`);

		// A offline mit laufendem Plugin
		await a.evaluate(() => app.plugins.plugins.tandem.conn.stop());
		await edit(a, 0, 10, "Kopf", "Kopf (A)");
		await a.evaluate(async () => {
			await app.vault.create("Alt/neu.md", "offline neu\n");
			await app.vault.delete(app.vault.getFileByPath("Alt/10.md"));
			await app.vault.rename(app.vault.getFileByPath("Alt/11.md"), "Alt/11b.md");
		});
		for (let i = 0; i < 10; i++) want[`Alt/${i}.md`] = want[`Alt/${i}.md`].replace("Kopf", "Kopf (A)");
		want["Alt/neu.md"] = "offline neu\n";
		delete want["Alt/10.md"];
		want["Alt/11b.md"] = want["Alt/11.md"];
		delete want["Alt/11.md"];
		// B ändert derweil dieselben und andere Notizen
		await edit(b, 5, 10, "Ende", "Ende (B)");
		await edit(b, 40, 45, "Ende", "Ende (B)");
		for (const i of [5, 6, 7, 8, 9, 40, 41, 42, 43, 44]) want[`Alt/${i}.md`] = want[`Alt/${i}.md`].replace("Ende", "Ende (B)");
		await sleep(3000);
		const db = await a.evaluate(() => app.plugins.plugins.tandem.sync.o.store.dbName);
		const seq = await b.evaluate(() => { const s = app.plugins.plugins.tandem.sync; return s.o.store.getMeta(`seq:${s.o.space}`); });
		check(seq > 0, `Nummer bei B: ${seq}`);
		await off(a);
		await off(b);

		// Von außen geändert, solange nichts läuft; bei 30–34 gilt der Dateistand wie nach einem Abbruch schon als abgeglichen.
		await edit(a, 20, 25, "Mitte", "Mitte (außen)");
		await edit(a, 30, 35, "Mitte", "Mitte (Abbruch)");
		for (let i = 20; i < 25; i++) want[`Alt/${i}.md`] = want[`Alt/${i}.md`].replace("Mitte", "Mitte (außen)");
		for (let i = 30; i < 35; i++) want[`Alt/${i}.md`] = want[`Alt/${i}.md`].replace("Mitte", "Mitte (Abbruch)");
		await a.evaluate(async (name, seq) => {
			const req = (r) => new Promise((ok, fail) => ((r.onsuccess = () => ok(r.result)), (r.onerror = () => fail(r.error))));
			const db = await req(indexedDB.open(name));
			const get = (k) => req(db.transaction("meta").objectStore("meta").get(k));
			const key = (await req(db.transaction("meta").objectStore("meta").getAllKeys())).find((k) => k.startsWith("stats:"));
			const stats = await get(key);
			for (let i = 30; i < 35; i++) {
				const { mtime, size } = app.vault.getFileByPath(`Alt/${i}.md`).stat;
				stats[`Alt/${i}.md`] = [mtime, size];
			}
			await req(db.transaction("meta", "readwrite").objectStore("meta").put(stats, key));
			// Auch, was B eben geändert hat, gilt schon als nachgeholt (Absturz direkt nach dem Verbinden).
			await req(db.transaction("meta", "readwrite").objectStore("meta").put(seq, key.replace("stats:", "seq:")));
			db.close();
		}, db, seq);

		await server.stop();
		await server.start(BIN);
		await on(b);
		await on(a);
		for (const h of [a, b])
			await waitFor(() => h.evaluate(async () => { const s = app.plugins.plugins.tandem.sync; return (await s.o.store.getMeta(`recovered:${s.o.space}`)) === true; }), { timeout: 40000, what: "Vollabgleich fertig" });
		await sleep(2000);
		await idle(a);
		await idle(b);
		for (const [h, who] of [[a, "A"], [b, "B"]]) {
			const got = await all(h);
			const wrong = [...new Set([...Object.keys(want), ...Object.keys(got)])].filter((p) => got[p] !== want[p]);
			if (wrong.length) console.log(JSON.stringify(wrong.slice(0, 5).map((p) => [p, got[p] ?? null, want[p] ?? null])));
			check(wrong.length === 0, `${who}: alle ${Object.keys(want).length} Notizen richtig (falsch: ${wrong.length})`);
		}
	} finally {
		await a.close();
		await b.close();
		await server.close();
	}
}
