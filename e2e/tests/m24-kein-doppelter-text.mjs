// Doppelter/verschachtelter Text (Vorfall 12.11.) und verlorene Offline-Änderungen:
// 1. A tippt ohne Pause, B öffnet und verlässt dieselbe Notiz immer wieder (Abgleich, Koppeln, Speichern überlappen).
// 2. Viele offline geänderte Notizen kommen nach dem Verbinden alle beim anderen auf der Platte an.
import { latencyProxy } from "../latency-proxy.mjs";
import { check, client, cursorTo, idle, isBound, openFile, readFile, sleep, startServer, type, waitFor } from "../lib.mjs";

const TEXT = "So geht's: erst lesen, dann schreiben. ";

export default async function () {
	const real = await startServer({ rust: true });
	const proxy = await latencyProxy(real.url, Number(process.env.DELAY ?? 15));
	const hs = [];
	try {
		const a = await client({ ...real, url: proxy.url }, "alice", { device: "A" });
		const b = await client({ ...real, url: proxy.url }, "bob", { device: "B" });
		hs.push(a, b);
		await a.evaluate(() => app.vault.create("Live.md", "# Live\n \n- \n"));
		await a.evaluate(() => app.vault.create("Andere.md", "anderer Text\n"));
		await waitFor(() => b.evaluate(() => !!app.vault.getFileByPath("Live.md") && !!app.vault.getFileByPath("Andere.md")), { what: "Notizen bei B" });
		await openFile(a, "Live.md");
		await waitFor(() => isBound(a, "Live.md"), { what: "A gekoppelt" });
		await cursorTo(a, 2);

		let done = false;
		const hop = (async () => {
			for (let i = 0; !done; i++) {
				await openFile(b, "Live.md");
				await sleep([30, 90, 250, 700, 2300][i % 5]);
				await openFile(b, "Andere.md");
				await sleep([10, 400, 40, 900][i % 4]);
			}
		})();
		const rounds = 12;
		for (let i = 0; i < rounds; i++) {
			await type(a, TEXT, 12);
			if (i % 3 === 2) await type(a, "\n", 12);
		}
		done = true;
		await hop;
		// Obsidian setzt die Liste bei Enter selbst fort – maßgeblich ist, wie oft der getippte Satz vorkommt.
		await openFile(a, "Andere.md");
		await sleep(3500);
		await idle(a);
		await idle(b);
		const [ta, tb] = [await readFile(a, "Live.md"), await readFile(b, "Live.md")];
		const typed = ta.replaceAll("- ", "").replace("# Live", "").replaceAll("\n", "").trim();
		if (ta !== tb || typed !== TEXT.repeat(rounds).trim()) console.log({ ta, tb });
		check(ta === tb, "A und B haben dieselbe Datei");
		check(typed === TEXT.repeat(rounds).trim(), "jeder Satz steht genau so oft da, wie er getippt wurde");

		// 2. Offline geänderte Notizen (ohne Verzögerung antwortet der Server schneller, als IndexedDB lädt)
		const n = 100;
		await a.evaluate(async (n) => {
			await app.vault.createFolder("Off");
			for (let i = 0; i < n; i++) await app.vault.create(`Off/${i}.md`, `Notiz ${i}\n`);
		}, n);
		await idle(a, 60000);
		await waitFor(() => b.evaluate((n) => app.vault.getFolderByPath("Off")?.children.length === n, n), { timeout: 60000, what: "Off bei B" });
		await sleep(4000);
		for (let r = 0; r < 2; r++) {
			await a.evaluate(
				async (n, r, url) => {
					const p = app.plugins.plugins.tandem;
					p.conn.stop();
					p.conn.opts.url = url;
					for (let i = 0; i < n; i++) await app.vault.process(app.vault.getFileByPath(`Off/${i}.md`), (t) => `${t}offline ${r}\n`);
				},
				n,
				r,
				real.url.replace("http", "ws") + "/ws",
			);
			await sleep(4500);
			await a.evaluate(() => void app.plugins.plugins.tandem.conn.start());
			await sleep(2500);
			await idle(a, 60000);
			await idle(b, 60000);
			const missing = await b.evaluate(
				async (n, r) => {
					let m = 0;
					for (let i = 0; i < n; i++) if (!(await app.vault.read(app.vault.getFileByPath(`Off/${i}.md`))).endsWith(`offline ${r}\n`)) m++;
					return m;
				},
				n,
				r,
			);
			check(missing === 0, `Runde ${r + 1}: alle ${n} offline geänderten Notizen bei B (fehlend: ${missing})`);
		}
	} finally {
		for (const h of hs) await h.close();
		await proxy.close();
		await real.close();
	}
}
