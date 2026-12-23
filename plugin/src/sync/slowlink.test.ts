import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

vi.mock("obsidian", () => ({ normalizePath: (p: string) => p, TFile: class { stat = { mtime: 1, size: 1 }; constructor(public path: string) {} }, TFolder: class {}, MarkdownView: class { file: unknown; editor: unknown; lastSavedData: unknown }, Notice: class {}, Platform: {}, requestUrl: () => {}, setIcon: () => {}, setTooltip: () => {} }));
const realTick = setImmediate;
/** Künstliche Zeit in Schritten; dazwischen echte Zeit für crypto.subtle. */
async function run(ms: number) {
	for (const end = Date.now() + ms; Date.now() < end; ) {
		await vi.advanceTimersByTimeAsync(Math.min(500, end - Date.now()));
		// Ein eigener Hash kommt erst zurück, wenn die davor fertig sind – auch auf einem ausgelasteten Rechner.
		for (let i = 0; i < 3; i++) await crypto.subtle.digest("SHA-256", new Uint8Array(1)).then(() => new Promise((ok) => realTick(ok)));
	}
}
// Der echte Editor braucht ein DOM. Hier zählt nur, womit gekoppelt wird.
const bindings: { cm: { text: string }; ytext: Y.Text }[] = [];
vi.mock("../editor/collab", () => ({
	filePathOf: (st: { path: string }) => st.path,
	bindEditor: (cm: { text: string }, _p: string, ytext: Y.Text) => {
		cm.text = ytext.toString();
		ytext.observe(() => (cm.text = ytext.toString()));
		bindings.push({ cm, ytext });
	},
	unbindEditor: () => {},
}));
(globalThis as { window?: unknown }).window ??= globalThis;
const { TFile, MarkdownView } = (await import("obsidian")) as unknown as { TFile: new (p: string) => { path: string }; MarkdownView: new () => { file: unknown; editor: unknown; lastSavedData: unknown } };
const { SpaceSync } = await import("./SpaceSync");
const { sha256Hex } = await import("../disk/diff");

/** Server mit begrenzter Leitung: Antworten gehen strikt nacheinander über die Bandbreite. */
function world(notes: Record<string, string>, link: { kbps: number; latency: number }) {
	const files = new Map<string, { path: string }>();
	const disk = new Map<string, string>();
	const docs = new Map(Object.entries(notes).map(([id, t]) => [`s/${id}`, serverDoc(t)]));
	const handlers = new Map<string, { onSync(sub: number, d: Uint8Array): void }>();
	let free = 0;
	const conn = {
		status: "online",
		mute: false,
		lastReceived: 0,
		welcome: { spaces: [{ id: "s", role: "write" }] },
		register: (n: string, h: never) => void handlers.set(n, h),
		unregister: (n: string, h: never) => handlers.get(n) === h && handlers.delete(n),
		onStatus: () => () => {},
		onChanges: () => () => {},
		onUnclaimed: () => () => {},
		roundtrip: async () => true,
		send: (m: { type: number; doc?: string; sub?: number; data?: Uint8Array }) => {
			if (m.type !== 2 || conn.mute) return true;
			const d = docs.get(m.doc!) ?? new Y.Doc();
			docs.set(m.doc!, d);
			if (m.sub !== 0) return Y.applyUpdate(d, m.data!), true;
			const diff = Y.encodeStateAsUpdate(d, m.data!);
			free = Math.max(free, Date.now() + link.latency) + (diff.length * 8) / link.kbps;
			setTimeout(() => {
				conn.lastReceived = Date.now();
				handlers.get(m.doc!)?.onSync(1, diff);
				handlers.get(m.doc!)?.onSync(0, Y.encodeStateVector(d));
			}, free - Date.now());
			return true;
		},
	};
	const created: [string, string][] = [];
	const vault = {
		getFileByPath: (p: string) => files.get(p) ?? null,
		getAbstractFileByPath: (p: string) => files.get(p) ?? null,
		getFolderByPath: () => ({}),
		getFiles: () => [...files.values()],
		read: async (f: { path: string }) => disk.get(f.path)!,
		create: async (p: string, t: string) => (created.push([p, t]), files.set(p, new TFile(p)), void disk.set(p, t)),
		process: async (f: { path: string }, fn: (t: string) => string) => (disk.set(f.path, fn(disk.get(f.path)!)), disk.get(f.path)!),
	};
	const leaves: unknown[] = [];
	const meta = new Map<string, unknown>();
	const metaLog: string[] = [];
	const recs = new Map<string, unknown>();
	const store = { get: async (n: string) => recs.get(n), put: async (d: { name: string }) => void recs.set(d.name, d), getMeta: async (k: string) => meta.get(k), setMeta: async (k: string, v: unknown) => void (metaLog.push(k), meta.set(k, v)), setMetaDurable: async (k: string, v: unknown) => void (metaLog.push(k), meta.set(k, v)), setMetas: async (v: Record<string, unknown>) => { for (const k in v) metaLog.push(k), meta.set(k, v[k]); }, names: async () => [] };
	const app = { vault, workspace: { getLeavesOfType: () => leaves } };
	const sync = new SpaceSync({ app, conn, store, space: "s", ignore: [], user: () => ({ id: "ich", name: "Ich", color: "#000" }), http: () => ({}) } as never);
	const deliver = (id: string, u: Uint8Array) => handlers.get(`s/${id}`)!.onSync(2, u);
	return { deliver, files, disk, docs, conn, created, vault, leaves, meta, metaLog, recs, sync, app };
}
function serverDoc(t: string) {
	const d = new Y.Doc();
	if (t) d.getText("content").insert(0, t);
	return d;
}
/** Wie `start`, aber ohne Vault-Ereignisse und Index-Doc: Einträge stehen fest. */
async function wire(w: ReturnType<typeof world>, entries: Record<string, { hash?: string; origin?: string }>) {
	const { DiskBridge } = await import("../disk/DiskBridge");
	const { EditorBinder } = await import("../editor/EditorBinder");
	const x = w.sync as unknown as Record<string, any>;
	const at = (id: string) => ({ path: `${id}.md`, kind: "md", ts: 1, origin: "anderes", ...entries[id] });
	x.index = {
		get: (id: string) => (id in entries ? at(id) : undefined),
		idForPath: (p: string) => (p.slice(0, -3) in entries ? p.slice(0, -3) : undefined),
		contested: () => false,
		conflicts: () => [],
		live: () => Object.keys(entries).map((id) => [id, at(id)]),
	};
	x.bridge = new DiskBridge(w.app as never, w.sync.docs, x.index, {
		isBound: (p) => x.binder.isBound(p),
		isOpening: (p) => x.binder.isOpening(p),
		origin: () => "ich",
		readOnly: () => false,
		queueReconcile: (id) => x.trackReconcile(id),
	});
	x.binder = new EditorBinder({ app: w.app as never, docs: w.sync.docs, docIdFor: (f) => x.index.idForPath(f.path), prepare: (id) => x.bridge.reconcile(id), abandoned: (id) => x.trackReconcile(id), localUser: () => ({ id: "ich", name: "Ich", color: "#000" }), readOnly: () => false, onUnbound: (_p, id) => x.closed?.(id) });
	w.sync.docs.onRemoteUpdate = (id) => x.binder.isBound(`${id}.md`) || x.trackReconcile(id);
	x.started = true;
	return x;
}

beforeEach(() => void vi.useFakeTimers({ now: 1_000_000 }));
afterEach(() => void vi.useRealTimers());

describe("Erstabgleich über eine schmale Leitung", () => {
	for (const [kb, mbit] of [[10, 1], [30, 2], [100, 10]] as const)
		it(`500 Notizen zu ${kb} KB bei ${mbit} Mbit/s: nichts leer, alles vollständig`, async () => {
			const n = 500;
			const notes = Object.fromEntries(Array.from({ length: n }, (_, i) => [`n${i}`, `Notiz ${i} ` + "x".repeat(kb * 1024)]));
			const w = world(notes, { kbps: mbit * 1000, latency: 40 });
			const x = await wire(w, Object.fromEntries(Object.keys(notes).map((id) => [id, { hash: "h" }])));
			for (const id in notes) x.trackReconcile(id);
			await vi.advanceTimersByTimeAsync(((n * kb * 8.2) / mbit) * 1.3 + 30_000);
			expect(w.created.filter(([, t]) => t === "").length).toBe(0);
			expect(Object.keys(notes).filter((id) => w.disk.get(`${id}.md`) !== notes[id]).length).toBe(0);
			expect(x.incomplete.size).toBe(0);
		}, 120_000);
});

describe("Fehlgeschlagener Abgleich", () => {
	it("Datei gesperrt (EBUSY): weder Nummer noch Dateistand gelten als erledigt, der Versuch wird wiederholt", async () => {
		const w = world({ a: "alt" }, { kbps: 1e6, latency: 1 });
		const x = await wire(w, { a: {} });
		x.trackReconcile("a");
		await vi.advanceTimersByTimeAsync(1000);
		w.disk.set("a.md", "alt + extern");
		const process = w.vault.process;
		w.vault.process = async () => Promise.reject(new Error("EBUSY"));
		vi.spyOn(console, "warn").mockImplementation(() => {});
		x.seq = 9;
		x.trackReconcile("a");
		await vi.advanceTimersByTimeAsync(1000);
		await w.sync.settle(true);
		// Die Nummer darf weiter, aber erst, nachdem die offene Notiz vermerkt ist.
		expect(w.meta.get("incomplete:s")).toEqual(["a"]);
		expect(w.metaLog.indexOf("incomplete:s")).toBeLessThan(w.metaLog.indexOf("seq:s"));
		expect((w.meta.get("stats:s") as object | undefined) ?? {}).not.toHaveProperty(["a.md"]);
		w.vault.process = process;
		await vi.advanceTimersByTimeAsync(20_000);
		expect(w.docs.get("s/a")!.getText("content").toString()).toBe("alt + extern");
		expect(w.meta.get("seq:s")).toBe(9);
		expect(w.meta.get("incomplete:s")).toEqual([]);
		vi.restoreAllMocks();
	});

	it("nicht anlegbarer Name: Nummer rückt vor, Abstand wächst auf eine Stunde, ein Hinweis", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const w = world({ "Was?": "Text" }, { kbps: 1e6, latency: 1 });
		const x = await wire(w, { "Was?": {} });
		const told: unknown[] = [];
		x.o.onStuck = (kind: string, paths: string[]) => told.push([kind, paths]);
		let tries = 0;
		w.vault.create = async () => (tries++, Promise.reject(new Error("File name cannot contain ?")));
		x.seq = 9;
		x.trackReconcile("Was?");
		await vi.advanceTimersByTimeAsync(3 * 3_600_000);
		expect(w.meta.get("seq:s")).toBe(9);
		expect(w.meta.get("incomplete:s")).toEqual(["Was?"]);
		expect(told).toEqual([["file", ["Was?.md"]]]);
		const before = tries;
		await vi.advanceTimersByTimeAsync(5 * 3_600_000);
		expect(tries - before).toBeGreaterThanOrEqual(4);
		expect(tries - before).toBeLessThanOrEqual(6);
		vi.restoreAllMocks();
	});
});

describe("Notiz verlassen, während noch etwas ankommt", () => {
	/** Gekoppelte Notiz; der Tab zeigt schon eine andere Datei, Tandem hat das aber noch nicht bemerkt. */
	async function leaving() {
		const w = world({ a: "eins\n" }, { kbps: 1e6, latency: 1 });
		const x = await wire(w, { a: {} });
		w.files.set("a.md", new TFile("a.md"));
		w.disk.set("a.md", "eins\n");
		w.recs.set("s/a", { name: "s/a", state: Y.encodeStateAsUpdate(w.docs.get("s/a")!), base: "eins\n" });
		const cm = { text: "eins\n", state: { path: "a.md", doc: { toString: () => cm.text } } };
		const view = Object.assign(new MarkdownView(), { file: w.files.get("a.md"), editor: { cm }, lastSavedData: "eins\n" });
		w.leaves.push({ view });
		x.binder.refresh();
		await run(1000);
		expect(x.binder.isBound("a.md")).toBe(true);
		view.file = new TFile("b.md");
		cm.state.path = "b.md";
		const before = Y.encodeStateVector(w.docs.get("s/a")!);
		w.docs.get("s/a")!.getText("content").insert(5, "zwei\n");
		return { w, x, update: Y.encodeStateAsUpdate(w.docs.get("s/a")!, before) };
	}

	it("kommt nach dem Entkoppeln in die Datei, ohne neues Abo", async () => {
		const { w, x, update } = await leaving();
		w.deliver("a", update);
		const send = vi.spyOn(w.conn, "send");
		x.binder.refresh();
		expect(x.binder.isBound("a.md")).toBe(false);
		await run(2500);
		expect(w.disk.get("a.md")).toBe("eins\nzwei\n");
		expect(send).not.toHaveBeenCalled();
	});

	it("gleich danach beendet: beim nächsten Start vorgemerkt", async () => {
		const { w, x, update } = await leaving();
		w.deliver("a", update);
		x.binder.refresh();
		await w.sync.stop();
		expect(w.meta.get("incomplete:s")).toEqual(["a"]);
	});
});

describe("Neustart", () => {
	it("vermerkte offene Notiz wird nachgeholt, auch wenn Nummer und Dateistand sie nicht mehr melden", async () => {
		const w = world({ a: "alt neu" }, { kbps: 1e6, latency: 1 });
		const index = new Y.Doc();
		index.getMap("files").set("a", { path: "a.md", kind: "md", ts: 1, origin: "anderes" });
		w.docs.set("s/_index", index);
		w.recs.set("s/_index", { name: "s/_index", state: Y.encodeStateAsUpdate(index) });
		w.recs.set("s/a", { name: "s/a", state: Y.encodeStateAsUpdate(serverDoc("alt")), base: "alt" });
		// Der Server hat denselben Verlauf und eine Änderung mehr.
		const d = new Y.Doc();
		Y.applyUpdate(d, (w.recs.get("s/a") as { state: Uint8Array }).state);
		d.getText("content").insert(3, " neu");
		w.docs.set("s/a", d);
		w.files.set("a.md", new TFile("a.md"));
		w.disk.set("a.md", "alt");
		w.meta.set("stats:s", { "a.md": [1, 1] });
		w.meta.set("seq:s", 9);
		w.meta.set("incomplete:s", ["a"]);
		const on = () => ({});
		Object.assign(w.vault, { on });
		Object.assign(w.app.workspace, { on });
		void w.sync.start();
		await run(5000);
		expect(w.disk.get("a.md")).toBe("alt neu");
		expect(w.meta.get("incomplete:s")).toEqual([]);
	});
});

describe("Notiz öffnen, deren Inhalt nur der Server kennt", () => {
	async function open(o: { disk: string; server: string; hash?: string }) {
		const w = world({ a: o.server }, { kbps: 1e6, latency: 1 });
		const x = await wire(w, { a: { hash: o.hash } });
		const file = new TFile("a.md");
		w.files.set("a.md", file);
		w.disk.set("a.md", o.disk);
		const cm = { text: o.disk, state: { path: "a.md", doc: { toString: () => cm.text } } };
		const view = Object.assign(new MarkdownView(), { file, editor: { cm }, lastSavedData: o.disk });
		w.leaves.push({ view });
		w.conn.mute = true;
		x.binder.refresh();
		return { w, x, cm, view };
	}
	const save = (o: Awaited<ReturnType<typeof open>>, t: string) => {
		o.cm.text = t;
		o.w.disk.set("a.md", t);
		o.view.lastSavedData = t;
		o.x.trackReconcile("a");
	};

	it("Server antwortet nicht: Editor behält die Datei; danach gekoppelt, Getipptes genau einmal, Fremdes erhalten", async () => {
		const o = await open({ disk: "Zeile 1\nZeile 2\n", server: "Zeile 1\nZeile 2\nvon B\n", hash: await sha256Hex("Zeile 1\nZeile 2\n") });
		await run(6000);
		expect(o.cm.text).toBe("Zeile 1\nZeile 2\n");
		expect(o.x.binder.isBound("a.md")).toBe(false);
		save(o, "getippt\nZeile 1\nZeile 2\n");
		await run(8000);
		expect(o.w.disk.get("a.md")).toBe("getippt\nZeile 1\nZeile 2\n");
		// Beim Öffnen noch nicht Gespeichertes
		o.cm.text = "getippt!\nZeile 1\nZeile 2\n";
		o.w.conn.mute = false;
		await run(130_000);
		expect(o.x.binder.isBound("a.md")).toBe(true);
		expect(o.cm.text).toBe("getippt!\nZeile 1\nZeile 2\nvon B\n");
		expect(o.w.docs.get("s/a")!.getText("content").toString()).toBe("getippt!\nZeile 1\nZeile 2\nvon B\n");
	});

	it("eingetragen, aber noch nicht hochgeladen: weder Datei noch Editor werden geleert", async () => {
		const o = await open({ disk: "Inhalt\n", server: "", hash: await sha256Hex("Inhalt\n") });
		o.w.conn.mute = false;
		for (let i = 0; i < 3; i++) {
			o.x.trackReconcile("a");
			await run(5000);
		}
		expect(o.w.disk.get("a.md")).toBe("Inhalt\n");
		expect(o.cm.text).toBe("Inhalt\n");
		// Der Upload des anderen Geräts kommt an
		o.w.docs.get("s/a")!.getText("content").insert(0, "Inhalt\n");
		await run(70_000);
		expect(o.x.binder.isBound("a.md")).toBe(true);
		expect(o.cm.text).toBe("Inhalt\n");
	});

	it("leere neue Notiz eines anderen koppelt sofort", async () => {
		const o = await open({ disk: "", server: "", hash: await sha256Hex("") });
		o.w.conn.mute = false;
		await run(9000);
		expect(o.x.binder.isBound("a.md")).toBe(true);
	});

	it("Datei leer, Ansicht zeigt noch Text: kein Abgleich im Kreis, koppelt sobald die Ansicht nachzieht", async () => {
		const o = await open({ disk: "Text", server: "", hash: await sha256Hex("") });
		o.w.conn.mute = false;
		o.w.disk.set("a.md", "");
		const reconcile = vi.spyOn(o.x.bridge, "reconcile");
		await run(60_000);
		expect(reconcile.mock.calls.length).toBeLessThan(40);
		expect(o.cm.text).toBe("Text");
		o.cm.text = o.view.lastSavedData = "";
		await run(31_000);
		expect(o.x.binder.isBound("a.md")).toBe(true);
	});

	it("beim Koppeln von außen umbenannt: koppelt gleich unter dem neuen Pfad", async () => {
		const w = world({ a: "Text" }, { kbps: 1e6, latency: 200 });
		const entries: Record<string, object> = { a: {} };
		const x = await wire(w, entries);
		const file = new TFile("a.md");
		w.files.set("a.md", file);
		w.disk.set("a.md", "Text");
		const cm = { text: "Text", state: { path: "a.md", doc: { toString: () => cm.text } } };
		w.leaves.push({ view: Object.assign(new MarkdownView(), { file, editor: { cm }, lastSavedData: "Text" }) });
		x.binder.refresh();
		await run(50);
		const at = { path: "neu.md", kind: "md", ts: 1, origin: "anderes" };
		Object.assign(x.index, { get: () => at, idForPath: (p: string) => (p === "neu.md" ? "a" : undefined) });
		w.files.delete("a.md");
		file.path = cm.state.path = "neu.md";
		w.files.set("neu.md", file);
		w.disk.set("neu.md", "Text");
		await run(900);
		expect(x.binder.isBound("neu.md")).toBe(true);
		expect(x.binder.isOpening("a.md")).toBe(false);
	});

	it("Inhalt nie hochgeladen: genau ein Hinweis nach einigen Minuten", async () => {
		const o = await open({ disk: "Inhalt\n", server: "", hash: await sha256Hex("Inhalt\n") });
		const told: unknown[] = [];
		o.x.o.onStuck = (kind: string, paths: string[]) => told.push([kind, paths]);
		o.w.conn.mute = false;
		await run(200_000);
		expect(told).toEqual([]);
		await run(900_000);
		expect(told).toEqual([["content", ["a.md"]]]);
	});
});
