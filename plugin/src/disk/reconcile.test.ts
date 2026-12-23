import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

vi.mock("obsidian", () => {
	class TFile {
		parent: unknown = null;
		constructor(public path: string) {}
	}
	class TFolder {
		parent: unknown = null;
		children: { path: string; parent: unknown }[] = [];
		constructor(public path: string) {}
		isRoot() {
			return this.path === "/";
		}
	}
	return { normalizePath: (p: string) => p, TFile, TFolder };
});
const { TFile, TFolder } = (await import("obsidian")) as unknown as { TFile: new (p: string) => { path: string; parent: unknown }; TFolder: new (p: string) => { path: string; parent: unknown; children: { path: string; parent: unknown }[] } };
const { DiskBridge } = await import("./DiskBridge");

/** Eine Notiz mit Datei, Doc und Grundlage; `during` läuft, während der Abgleich auf den Server wartet. */
function note(opts: { disk: string; doc?: string; base?: string; synced?: boolean; origin?: string; hash?: string; during?: (n: ReturnType<typeof state>) => void }) {
	const n = state(opts);
	const file = new TFile("N.md");
	const vault = {
		getFileByPath: (p: string) => (p === file.path ? file : null),
		getFolderByPath: () => null,
		read: async () => n.disk,
		process: async (_f: unknown, fn: (d: string) => string) => (n.disk = fn(n.disk)),
		create: vi.fn(async (p: string) => void n.created.push(p)),
	};
	const docs = {
		withDoc: async (_id: string, fn: (s: unknown, l: unknown) => Promise<void>) => {
			opts.during?.(n);
			await fn(
				{ doc: n.doc, synced: opts.synced ?? true, lastError: null },
				{
					get base() {
						return n.base;
					},
					setBase: (b: string) => (n.base = b),
				},
			);
		},
	};
	const index = { get: () => n.entry, contested: () => false };
	const bridge = new DiskBridge({ vault } as never, docs as never, index as never, {
		isBound: () => n.bound,
		isOpening: () => n.opening,
		origin: () => "ich",
		readOnly: () => false,
		queueReconcile: (id) => n.queued.push(id),
	});
	return { n, bridge };
}
function state(o: { disk: string; doc?: string; base?: string; origin?: string; hash?: string }) {
	const doc = new Y.Doc();
	if (o.doc) doc.getText("content").insert(0, o.doc);
	return { disk: o.disk, base: o.base, doc, text: () => doc.getText("content").toString(), bound: false, opening: false, created: [] as string[], queued: [] as string[], entry: { path: "N.md", kind: "md", ts: 1, origin: o.origin, hash: o.hash } };
}

describe("DiskBridge.reconcile", () => {
	it("übernimmt lokale und fremde Änderungen", async () => {
		const { n, bridge } = note({ base: "a\nb\n", disk: "A\nb\n", doc: "a\nb\nc\n" });
		expect(await bridge.reconcile("x")).toBe(true);
		expect(n.text()).toBe("A\nb\nc\n");
		expect(n.disk).toBe("A\nb\nc\n");
		expect(n.base).toBe("A\nb\nc\n");
	});

	it("nimmt die Grundlage von jetzt, nicht die vom Beginn des Wartens", async () => {
		// Währenddessen getippt und gespeichert: Datei und Doc enthalten den Satz, die Grundlage wurde nachgezogen.
		const { n, bridge } = note({
			base: "# T\n \n",
			disk: "# T\nSo geht's:\n",
			doc: "# T\nSo geht's: weiter\n",
			during: (n) => (n.base = "# T\nSo geht's:\n"),
		});
		await bridge.reconcile("x");
		expect(n.text()).toBe("# T\nSo geht's: weiter\n");
	});

	it("inzwischen im Editor gekoppelt: Datei nicht mehr anfassen", async () => {
		const { n, bridge } = note({ base: "alt", disk: "alt", doc: "alt und neu", during: (n) => (n.bound = true) });
		await bridge.reconcile("x");
		expect(n.disk).toBe("alt");
		expect(n.base).toBe("alt");
	});

	it("wird gerade geöffnet: Datei → Doc ja, Doc → Datei nein", async () => {
		const { n, bridge } = note({ base: "a\nb\n", disk: "A\nb\n", doc: "a\nb\nc\n", during: (n) => (n.opening = true) });
		await bridge.reconcile("x");
		expect(n.text()).toBe("A\nb\nc\n");
		expect(n.disk).toBe("A\nb\n");
		expect(n.base).toBe("A\nb\n");
	});

	it("fremde Notiz, Server hat noch nicht geantwortet: eigene Datei nicht einfügen (sonst doppelt)", async () => {
		const { n, bridge } = note({ disk: "Inhalt", synced: false, origin: "anderes Gerät", hash: "anders" });
		expect(await bridge.reconcile("x")).toBe(false);
		expect(n.text()).toBe("");
		// Eigene neue Notiz offline: wie bisher ins Doc
		const own = note({ disk: "Inhalt", synced: false, origin: "ich" });
		await own.bridge.reconcile("x");
		expect(own.n.text()).toBe("Inhalt");
	});

	it("gleichzeitig hier und dort angelegt: beide Fassungen bleiben, Gemeinsames steht einmal da", async () => {
		const merged = async (disk: string, doc: string, created = true) => {
			const { n, bridge } = note({ disk, doc, origin: "anderes", hash: "h" });
			if (created) bridge.justCreated.set("N.md", { at: Date.now() });
			expect(await bridge.reconcile("x")).toBe(true);
			expect(n.disk).toBe(n.text());
			expect(n.base).toBe(n.text());
			expect(bridge.justCreated.size).toBe(created && disk === "" ? 1 : 0);
			// Noch ein Abgleich ändert nichts mehr
			await bridge.reconcile("x");
			expect(n.disk).toBe(n.text());
			return n.text();
		};
		const both = await merged("von B\n", "von A\n");
		expect(both.match(/von A/g)?.length).toBe(1);
		expect(both.match(/von B/g)?.length).toBe(1);
		const tpl = "# Tagesnotiz\n\n## Aufgaben für heute\n\n## Notizen zum Tag\n";
		const day = await merged(tpl + "Termin beim Arzt\n", tpl + "Einkauf erledigt\n");
		for (const l of ["# Tagesnotiz", "## Aufgaben für heute", "## Notizen zum Tag", "Termin beim Arzt", "Einkauf erledigt"]) expect(day.split(l).length).toBe(2);
		expect(await merged("gleich\n", "gleich\n")).toBe("gleich\n");
		expect(await merged("eins\n", "eins\nzwei\n")).toBe("eins\nzwei\n");
		expect(await merged("", "von A\n")).toBe("von A\n");
		// Vorgefunden (Umstieg, verlorene Datenbank): wie bisher gilt die Datei, nichts steht doppelt da.
		expect(await merged("a\nB\nc\n", "a\nb\nc\n", false)).toBe("a\nB\nc\n");
		expect(await merged("", "von A\n", false)).toBe("von A\n");
	});

	it("leer angelegt, gleich darauf füllt eine Vorlage die Datei: Fassung des anderen Geräts bleibt", async () => {
		const { n, bridge } = note({ disk: "", doc: "# Tag\nvon A\n", origin: "anderes", hash: "h" });
		bridge.justCreated.set("N.md", { at: Date.now() });
		await bridge.reconcile("x");
		// Dazwischen löst das eigene Schreiben noch einen Abgleich aus
		await bridge.reconcile("x");
		expect(n.disk).toBe("# Tag\nvon A\n");
		n.disk = "# Tag\nVorlage\n";
		await bridge.reconcile("x");
		expect(n.text().split("\n").filter(Boolean).sort()).toEqual(["# Tag", "Vorlage", "von A"]);
		expect(n.disk).toBe(n.text());
		// Ab jetzt ist Gelöschtes wieder gelöscht
		n.disk = "# Tag\nVorlage\n";
		await bridge.reconcile("x");
		expect(n.text()).toBe("# Tag\nVorlage\n");
	});

	it("Vorlage kommt erst nach der Frist: gewöhnliche Änderung", async () => {
		const { n, bridge } = note({ disk: "", doc: "von A\n", origin: "anderes", hash: "h" });
		bridge.justCreated.set("N.md", { at: Date.now() });
		await bridge.reconcile("x");
		vi.useFakeTimers({ now: Date.now() + 6000 });
		n.disk = "neu\n";
		await bridge.reconcile("x");
		vi.useRealTimers();
		expect(n.text()).toBe("neu\n");
		expect(bridge.justCreated.size).toBe(0);
	});

	it("während des Wartens umbenannt: nicht unter dem alten Pfad neu anlegen", async () => {
		const { n, bridge } = note({ base: "a", disk: "a", doc: "a", during: (n) => (n.entry = { ...n.entry, path: "Neu.md" }) });
		await bridge.reconcile("x");
		expect(n.created).toEqual([]);
		expect(n.queued).toEqual(["x"]);
	});
});

describe("DiskBridge.trashAll", () => {
	function vaultWith(paths: string[], hidden: Record<string, string[]> = {}) {
		const all = new Map<string, { path: string; parent: unknown; children?: { path: string; parent: unknown }[] }>();
		const root = new TFolder("/");
		const dir = (p: string): InstanceType<typeof TFolder> => {
			if (!p) return root;
			const have = all.get(p);
			if (have) return have as never;
			const d = new TFolder(p);
			d.parent = dir(p.split("/").slice(0, -1).join("/"));
			(d.parent as typeof d).children.push(d);
			all.set(p, d as never);
			return d;
		};
		for (const p of paths) {
			const f = new TFile(p);
			const d = dir(p.split("/").slice(0, -1).join("/"));
			f.parent = d;
			d.children.push(f);
			all.set(p, f);
		}
		const trashed: string[] = [];
		const drop = (f: { path: string; parent: unknown }) => {
			trashed.push(f.path);
			const parent = f.parent as InstanceType<typeof TFolder>;
			parent.children = parent.children.filter((c) => c !== f);
			for (const k of [...all.keys()]) if (k === f.path || k.startsWith(f.path + "/")) all.delete(k);
		};
		const get = (p: string) => all.get(p) ?? null;
		const app = {
			vault: {
				getAbstractFileByPath: get,
				getFileByPath: (p: string) => (get(p) instanceof TFile ? get(p) : null),
				getFolderByPath: (p: string) => (get(p) instanceof TFolder ? get(p) : null),
				delete: async (f: never) => drop(f),
				adapter: {
					list: async (p: string) => {
						const c = dir(p).children;
						return { files: [...c.filter((x) => x instanceof TFile).map((x) => x.path), ...(hidden[p] ?? [])], folders: c.filter((x) => x instanceof TFolder).map((x) => x.path) };
					},
				},
			},
			fileManager: { trashFile: async (f: never) => (drop(f), true) },
		};
		return { bridge: new DiskBridge(app as never, {} as never, { live: () => [] } as never, {} as never), trashed, all };
	}

	it("vollständig gelöschter Ordner geht als Ganzes", async () => {
		const p = ["Kurs/a.md", "Kurs/b.md", "Kurs/Bilder/c.png", "Rest.md"];
		const { bridge, trashed, all } = vaultWith(p);
		await bridge.trashAll(p.slice(0, 3));
		expect(trashed).toEqual(["Kurs"]);
		expect([...all.keys()]).toEqual(["Rest.md"]);
		expect(bridge.isOwnDelete("Kurs/a.md")).toBe(true);
	});

	it("bleibt etwas übrig – sichtbar oder versteckt –, wird einzeln gelöscht", async () => {
		const p = ["Kurs/a.md", "Kurs/b.md", "Kurs/bleibt.md"];
		const v = vaultWith(p);
		await v.bridge.trashAll(p.slice(0, 2));
		expect(v.trashed).toEqual(["Kurs/a.md", "Kurs/b.md"]);
		expect(v.all.has("Kurs/bleibt.md")).toBe(true);
		const h = vaultWith(["Kurs/a.md", "Kurs/b.md"], { Kurs: ["Kurs/.geheim"] });
		await h.bridge.trashAll(["Kurs/a.md", "Kurs/b.md"]);
		expect(h.trashed.slice(0, 2)).toEqual(["Kurs/a.md", "Kurs/b.md"]);
	});

	describe("währenddessen", () => {
		/** Ordner mit zwei gelöschten Notizen, dessen Papierkorb erst auf `finish()` fertig wird. */
		function slowTrash(live: [string, { path: string; kind: string }][] = []) {
			const v = vaultWith(["D/a.md", "D/b.md"]);
			const restored: string[] = [];
			let finish!: () => void;
			const app = v.bridge.app as unknown as { vault: Record<string, unknown>; fileManager: { trashFile(f: unknown): Promise<boolean> } };
			const drop = app.fileManager.trashFile;
			app.fileManager.trashFile = async (f) => {
				await new Promise<void>((ok) => (finish = ok));
				return drop(f);
			};
			const created: string[] = [];
			app.vault.create = async (p: string) => void created.push(`${p} ${v.all.has("D") ? "vor" : "nach"}`);
			app.vault.createFolder = async () => {};
			Object.assign(v.bridge, { index: { live: () => live }, hooks: { restore: (id: string) => restored.push(id) } });
			return { ...v, created, restored, finish: () => finish() };
		}
		const tick = () => new Promise((ok) => setTimeout(ok, 5));

		it("Schreiben unter dem Ordner wartet, bis er weg ist", async () => {
			const t = slowTrash();
			const done = t.bridge.trashAll(["D/a.md", "D/b.md"]);
			await tick();
			const write = (t.bridge as unknown as { write(p: string, c: string): Promise<void> }).write("D/neu.md", "neu");
			await tick();
			expect(t.created).toEqual([]);
			t.finish();
			await done;
			await write;
			expect(t.created).toEqual(["D/neu.md nach"]);
			// Die neue Datei löscht danach die Person: Das ist eine echte Löschung.
			expect(t.bridge.isOwnDelete("D/neu.md")).toBe(false);
		});

		it("scheitert das Löschen, verschluckt keine Marke das spätere echte", async () => {
			const v = vaultWith(["D/a.md", "D/b.md"]);
			vi.spyOn(console, "warn").mockImplementation(() => {});
			const app = v.bridge.app as unknown as { vault: Record<string, unknown>; fileManager: Record<string, unknown> };
			app.fileManager.trashFile = async () => false;
			app.vault.delete = async () => Promise.reject(new Error("EBUSY"));
			await v.bridge.trashAll(["D/a.md", "D/b.md"]);
			for (const p of ["D", "D/a.md", "D/b.md"]) expect(v.bridge.isOwnDelete(p)).toBe(false);
			vi.restoreAllMocks();
		});

		it("gerade im Entstehen: Ordner nicht als Ganzes", async () => {
			const t = slowTrash();
			(t.bridge as unknown as { writing: Map<string, number> }).writing.set("D/neu.md", 1);
			const done = t.bridge.trashAll(["D/a.md", "D/b.md"]);
			for (let i = 0; i < 2; i++) await tick(), t.finish();
			await tick();
			await done;
			expect(t.trashed[0]).toBe("D/a.md");
		});

		it("dauert der Papierkorb lange, gelten auch Ordner und Fremdes als eigenes Löschen; Fremdes wird wiederhergestellt", async () => {
			vi.useFakeTimers();
			const t = slowTrash([["n", { path: "D/neu.md", kind: "md" }]]);
			const done = t.bridge.trashAll(["D/a.md", "D/b.md"]);
			await vi.advanceTimersByTimeAsync(45_000);
			for (const p of ["D/a.md", "D/b.md", "D/neu.md", "D"]) expect(t.bridge.isOwnDelete(p)).toBe(true);
			t.finish();
			await done;
			expect(t.restored).toEqual(["n"]);
			vi.useRealTimers();
		});
	});
});
