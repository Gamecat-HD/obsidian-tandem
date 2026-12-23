// Bis 0.10.1 konnten offline geänderte Notizen liegen bleiben: lokal vollständig, aber nie beim Server und nicht mehr
// vorgemerkt. Der Test stellt genau diesen Zustand her (Vormerkung und Marken löschen). Nach dem nächsten Start muss alles
// ohne Öffnen ankommen, auch zusammen mit Änderungen des anderen; Nur-Lese-Geräte senden nichts.
import { check, client, idle, sleep, startServer, waitFor } from "../lib.mjs";

const N = 40;

export default async function () {
	const server = await startServer({ rust: true });
	const a = await client(server, "alice", { device: "A" });
	const b = await client(server, "bob", { device: "B" });
	const texts = (h) => h.evaluate(async (n) => Promise.all([...Array(n).keys()].map((i) => app.vault.adapter.read(`Alt/${i}.md`))), N);
	try {
		await a.evaluate(async (n) => {
			await app.vault.createFolder("Alt");
			for (let i = 0; i < n; i++) await app.vault.create(`Alt/${i}.md`, `Kopf ${i}\n\nMitte\n\nEnde\n`);
		}, N);
		await waitFor(() => b.evaluate((n) => app.vault.getFolderByPath("Alt")?.children.length === n, N), { what: "Notizen bei B" });
		await sleep(4000);
		await a.evaluate(async (n) => {
			const p = app.plugins.plugins.tandem;
			p.conn.stop();
			for (let i = 0; i < n; i++) await app.vault.process(app.vault.getFileByPath(`Alt/${i}.md`), (t) => t.replace("Kopf", "Kopf (A offline)"));
		}, N);
		await sleep(1500);
		await idle(a);
		// B ändert gleichzeitig die Hälfte
		await b.evaluate(async (n) => {
			for (let i = 0; i < n; i += 2) await app.vault.process(app.vault.getFileByPath(`Alt/${i}.md`), (t) => t.replace("Ende", "Ende (B)"));
		}, N);
		await sleep(1500);
		await a.evaluate(async () => {
			const s = app.plugins.plugins.tandem.sync;
			await s.docs.flushAllPersists();
			await s.settle(true);
			s.docs.dirty.clear();
			for (const k of ["dirty", "recovered", "settled"]) await s.o.store.setMeta(`${k}:${s.o.space}`, undefined);
			await app.plugins.plugins.tandem.restart();
		});
		await waitFor(() => a.evaluate(async () => {
			const s = app.plugins.plugins.tandem.sync;
			return (await s.o.store.getMeta(`recovered:${s.o.space}`)) === true;
		}), { timeout: 40000, what: "Nachreichen fertig" });
		await sleep(2500);
		await idle(a);
		await idle(b);
		for (const [h, who] of [[a, "A"], [b, "B"]]) {
			const wrong = (await texts(h)).map((t, i) => [i, t]).filter(([i, t]) => t !== `Kopf (A offline) ${i}\n\nMitte\n\nEnde${i % 2 ? "" : " (B)"}\n`);
			if (wrong.length) console.log(JSON.stringify(wrong.slice(0, 4)));
			check(wrong.length === 0, `${who}: alle ${N} Notizen vollständig, nichts doppelt (falsch: ${wrong.length})`);
		}
		const r = await client(server, "reader", { device: "R" });
		try {
			await sleep(6500);
			const mark = await r.evaluate(async () => {
				const s = app.plugins.plugins.tandem.sync;
				return (await s.o.store.getMeta(`recovered:${s.o.space}`)) ?? null;
			});
			check(mark === null, "Nur-Lese-Gerät reicht nichts nach");
		} finally {
			await r.close();
		}
	} finally {
		await a.close();
		await b.close();
		await server.close();
	}
}
