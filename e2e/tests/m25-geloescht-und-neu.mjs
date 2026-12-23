// Gelöscht und am selben Pfad neu angelegt bzw. etwas anderes dorthin umbenannt: Beim anderen darf der neue Eintrag
// nicht den Inhalt der alten Datei übernehmen. Dazu: ganzer Ordner gelöscht, nachbearbeitete Notiz darin überlebt.
import { check, client, idle, readFile, sleep, startServer, waitFor } from "../lib.mjs";

const N = 20;

export default async function () {
	const server = await startServer({ rust: true });
	const a = await client(server, "alice", { device: "A" });
	const b = await client(server, "bob", { device: "B" });
	const online = (h) => h.evaluate(() => void app.plugins.plugins.tandem.conn.start());
	const settle = async () => {
		await sleep(2500);
		await idle(a, 60000);
		await idle(b, 60000);
	};
	try {
		await a.evaluate(async (n) => {
			await app.vault.createFolder("Neu");
			await app.vault.createFolder("Um");
			for (let i = 0; i < n; i++) {
				await app.vault.create(`Neu/${i}.md`, `alter Inhalt ${i}\n`);
				await app.vault.create(`Um/${i}.md`, `alt ${i}\n`);
				await app.vault.create(`Um/${i} quelle.md`, `quelle ${i}\n`);
			}
		}, N);
		await waitFor(() => b.evaluate((n) => app.vault.getMarkdownFiles().filter((f) => /^(Neu|Um)\//.test(f.path)).length === 3 * n, N), { what: "Notizen bei B" });
		await settle();

		// Einmal gesammelt (offline), einmal live
		for (const live of [false, true]) {
			if (!live) await a.evaluate(() => app.plugins.plugins.tandem.conn.stop());
			await a.evaluate(
				async (n, tag) => {
					for (let i = 0; i < n; i++) {
						await app.vault.delete(app.vault.getFileByPath(`Neu/${i}.md`));
						await app.vault.create(`Neu/${i}.md`, `neuer Inhalt ${tag} ${i}\n`);
						if (tag === "live") continue;
						await app.vault.delete(app.vault.getFileByPath(`Um/${i}.md`));
						await app.fileManager.renameFile(app.vault.getFileByPath(`Um/${i} quelle.md`), `Um/${i}.md`);
					}
				},
				N,
				live ? "live" : "offline",
			);
			await sleep(1000);
			if (!live) await online(a);
			await settle();
			for (const [h, who] of [[a, "A"], [b, "B"]]) {
				const wrong = await h.evaluate(
					async (n, tag) => {
						const out = [];
						const read = async (p) => (app.vault.getFileByPath(p) ? app.vault.read(app.vault.getFileByPath(p)) : null);
						for (let i = 0; i < n; i++) {
							const x = await read(`Neu/${i}.md`);
							const y = await read(`Um/${i}.md`);
							if (x !== `neuer Inhalt ${tag} ${i}\n`) out.push([`Neu/${i}.md`, x]);
							if (y !== `quelle ${i}\n`) out.push([`Um/${i}.md`, y]);
						}
						const files = app.vault.getMarkdownFiles().filter((f) => /^(Neu|Um)\//.test(f.path)).length;
						if (files !== 2 * n) out.push(["Anzahl", files]);
						return out;
					},
					N,
					live ? "live" : "offline",
				);
				if (wrong.length) console.log(JSON.stringify(wrong.slice(0, 6)));
				check(wrong.length === 0, `${live ? "live" : "offline"} ersetzt: ${who} hat überall den neuen Inhalt (falsch: ${wrong.length})`);
			}
		}

		// Ordner bei A gelöscht, bei B offline eine Notiz darin danach bearbeitet → sie überlebt, der Rest ist weg.
		await b.evaluate(() => app.plugins.plugins.tandem.conn.stop());
		await a.evaluate(() => app.vault.delete(app.vault.getFolderByPath("Neu"), true));
		await sleep(1500);
		await b.evaluate(() => app.vault.process(app.vault.getFileByPath("Neu/3.md"), (t) => t + "danach bearbeitet\n"));
		await sleep(1000);
		await online(b);
		await settle();
		for (const [h, who] of [[a, "A"], [b, "B"]]) {
			const left = await h.evaluate(() => app.vault.getMarkdownFiles().filter((f) => f.path.startsWith("Neu/")).map((f) => f.path));
			check(left.join() === "Neu/3.md", `${who}: nur die nachbearbeitete Notiz ist noch da (${left.join(", ")})`);
			check((await readFile(h, "Neu/3.md")) === "neuer Inhalt live 3\ndanach bearbeitet\n", `${who}: mit beiden Ständen`);
		}
	} finally {
		await a.close();
		await b.close();
		await server.close();
	}
}
