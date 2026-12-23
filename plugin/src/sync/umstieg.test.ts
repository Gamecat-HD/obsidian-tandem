import "fake-indexeddb/auto";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

vi.mock("obsidian", () => ({ normalizePath: (p: string) => p, TFile: class { stat = { mtime: 1, size: 1 }; constructor(public path: string) {} }, TFolder: class {}, MarkdownView: class {}, Notice: class {}, Platform: {}, requestUrl: () => {}, setIcon: () => {}, setTooltip: () => {} }));
vi.mock("../editor/collab", () => ({ filePathOf: () => "", bindEditor: () => {}, unbindEditor: () => {} }));
(globalThis as { window?: unknown }).window ??= globalThis;
type File = { path: string; stat: { mtime: number; size: number } };
const { TFile } = (await import("obsidian")) as unknown as { TFile: new (p: string) => File };
const { SpaceSync } = await import("./SpaceSync");
const { LocalStore } = await import("../docs/LocalStore");

const text = (d: Y.Doc | undefined) => d?.getText("content").toString();
const docOf = (t: string) => {
	const d = new Y.Doc();
	d.getText("content").insert(0, t);
	return d;
};
const copy = (d: Y.Doc, change?: (t: Y.Text) => void) => {
	const c = new Y.Doc();
	Y.applyUpdate(c, Y.encodeStateAsUpdate(d));
	if (change) change(c.getText("content"));
	return c;
};

let n = 0;
/** Server und Vault im Speicher, echte (nachgebildete) IndexedDB. */
async function world() {
	const docs = new Map<string, Y.Doc>();
	const handlers = new Map<string, { onSync(sub: number, d: Uint8Array): void }>();
	/** Reihenfolge des Gesendeten: `<doc> <sub>` */
	const sent: string[] = [];
	const conn = {
		status: "online",
		lastReceived: 0,
		welcome: { spaces: [{ id: "s", role: "write" }] },
		register: (k: string, h: never) => void handlers.set(k, h),
		unregister: (k: string, h: never) => handlers.get(k) === h && handlers.delete(k),
		onStatus: () => () => {},
		onChanges: () => () => {},
		unclaimed: null as ((name: string) => void) | null,
		onUnclaimed: (fn: (name: string) => void) => ((conn.unclaimed = fn), () => {}),
		roundtrip: async () => (await sleep(2), true),
		send: (m: { type: number; doc: string; sub: number; data: Uint8Array }) => {
			if (m.type !== 2) return true;
			sent.push(`${m.doc} ${m.sub}`);
			const d = docs.get(m.doc) ?? new Y.Doc();
			docs.set(m.doc, d);
			if (m.sub !== 0) return Y.applyUpdate(d, m.data), true;
			const [diff, sv] = [Y.encodeStateAsUpdate(d, m.data), Y.encodeStateVector(d)];
			setTimeout(() => {
				handlers.get(m.doc)?.onSync(1, diff);
				if (conn.welcome.spaces[0].role !== "read") handlers.get(m.doc)?.onSync(0, sv);
			}, 1);
			return true;
		},
	};
	const files = new Map<string, File>();
	const disk = new Map<string, string>();
	const events = new Map<string, (f: File) => void>();
	const put = (path: string, t: string, mtime = 1) => {
		const f = files.get(path) ?? new TFile(path);
		f.stat = { mtime, size: t.length };
		files.set(path, f);
		disk.set(path, t);
		return f;
	};
	const vault = {
		on: (k: string, fn: (f: File) => void) => (events.set(k, fn), {}),
		offref: () => {},
		getFileByPath: (p: string) => files.get(p) ?? null,
		getAbstractFileByPath: (p: string) => files.get(p) ?? null,
		getFolderByPath: () => ({}),
		getFiles: () => [...files.values()],
		read: async (f: File) => disk.get(f.path)!,
		create: async (p: string, t: string) => put(p, t),
		process: async (f: File, fn: (t: string) => string) => (disk.set(f.path, fn(disk.get(f.path)!)), disk.get(f.path)!),
	};
	const store = new LocalStore(`umstieg-${n++}`);
	await store.open();
	const app = { vault, workspace: { getLeavesOfType: () => [], on: () => ({}), offref: () => {} } };
	/** Erst starten, wenn die Datenbank gefüllt ist (gelesen wird schon beim Anlegen). */
	const start = async () => {
		const sync = new SpaceSync({ app, conn, store, space: "s", ignore: [], user: () => ({ id: "ich", name: "Ich", color: "#000" }), http: () => ({}) } as never);
		await sync.start();
		return sync;
	};
	return { docs, sent, conn, files, disk, events, put, store, start };
}
const sleep = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
afterEach(() => void vi.restoreAllMocks());

describe("Umstieg von 0.10.2", () => {
	it("übernimmt dessen IndexedDB: nur Geändertes wird abgeglichen, offline Geändertes kommt an", async () => {
		const w = await world();
		const index = new Y.Doc();
		const stats: Record<string, [number, number]> = {};
		const add = async (id: string, base: string, o: { local?: (t: Y.Text) => void; disk?: string; mtime?: number; seen?: number; edited?: number } = {}) => {
			index.getMap("files").set(id, { path: `${id}.md`, kind: "md", ts: 1, origin: "ich", hash: "h" });
			const server = docOf(base);
			w.docs.set(`s/${id}`, server);
			const t = o.disk ?? base;
			w.put(`${id}.md`, t, o.mtime);
			stats[`${id}.md`] = [o.seen ?? 1, t.length];
			// Genau die Felder, die 0.10.2 schreibt
			await w.store.put({ name: `s/${id}`, state: Y.encodeStateAsUpdate(copy(server, o.local)), base: o.local ? t : base, edited: o.edited, e2ee: undefined });
		};
		for (let i = 0; i < 50; i++) await add(`ruhig${i}`, `Text ${i}\n`);
		const local = (t: Y.Text) => t.insert(0, "offline\n");
		await add("vorgemerkt", "a\n", { local, disk: "offline\na\n", edited: 5 });
		// 0.10.2 hielt es für abgeglichen (Abo vor dem Laden), beim Server fehlt es.
		await add("vergessen", "b\n", { local, disk: "offline\nb\n", edited: 5 });
		await add("aussen", "c\n", { disk: "c\naußen\n", mtime: 9 });
		// Abbruch direkt nach dem Start: Dateistand schon vermerkt, Datei noch nicht übernommen.
		await add("abbruch", "d\n", { disk: "d\naußen\n", mtime: 9, seen: 9 });
		w.docs.set("s/_index", index);
		await w.store.put({ name: "s/_index", state: Y.encodeStateAsUpdate(index) });
		await w.store.setMeta("origin", "ich");
		await w.store.setMeta("seq:s", 40);
		await w.store.setMeta("stats:s", stats);
		await w.store.setMeta("based:s", Object.keys(stats).map((p) => p.slice(0, -3)));
		await w.store.setMeta("dirty:s", ["vorgemerkt"]);

		const sync = await w.start();
		await sleep(100);
		await sync.idle();
		const asked = () => new Set(w.sent.filter((x) => x.endsWith(" 0")).map((x) => x.slice(2, -2)));
		expect([...asked()].filter((id) => id.startsWith("ruhig"))).toEqual([]);
		expect(text(w.docs.get("s/aussen"))).toBe("c\naußen\n");
		expect(text(w.docs.get("s/abbruch"))).toBe("d\naußen\n");
		await sync.docs.flushDirty();
		expect(text(w.docs.get("s/vorgemerkt"))).toBe("offline\na\n");
		await recover(sync);
		expect(text(w.docs.get("s/vergessen"))).toBe("offline\nb\n");
		await sync.settle(true);
		expect(await w.store.getMeta("settled:s")).toBeTruthy();
		expect(Object.keys((await w.store.getMeta<object>("stats:s"))!).length).toBe(54);
		await sync.stop();
	});
});

type Sync = Awaited<ReturnType<Awaited<ReturnType<typeof world>>["start"]>>;
/** Ohne auf den Zeitgeber zu warten. */
const recover = (s: Sync) => (s as unknown as { recover(): Promise<void> }).recover();

describe("Einmaliger Vollabgleich", () => {
	/** Stand einer alten Version, die mitten im Nachholen beendet wurde: Die Nummer ist vorgerückt, der Rest fehlt. */
	async function old(count = 60) {
		const w = await world();
		const index = new Y.Doc();
		const files = index.getMap("files");
		const stats: Record<string, [number, number]> = {};
		const want: Record<string, string> = {};
		const add = async (id: string, o: { server?: (t: Y.Text) => void; local?: (t: Y.Text) => void; file?: string; base?: string; del?: boolean } = {}) => {
			const first = docOf(`${id}\nMitte\nEnde\n`);
			files.set(id, { path: `${id}.md`, kind: "md", ts: 5, origin: "anderes", hash: "h", ...(o.del ? { del: true } : {}) });
			w.docs.set(`s/${id}`, copy(first, o.server));
			const mine = copy(first, o.local);
			const base = o.base ?? text(mine)!;
			await w.store.put({ name: `s/${id}`, state: Y.encodeStateAsUpdate(mine), base, edited: o.local ? 3 : undefined, e2ee: undefined });
			if (!o.del) stats[`${id}.md`] = [1, w.put(`${id}.md`, o.file ?? base).stat.size];
		};
		const remote = (t: Y.Text) => t.insert(t.length, "von B\n");
		for (let i = 0; i < count; i++) {
			await add(`n${i}`, i % 3 ? {} : { server: remote });
			want[`n${i}.md`] = `n${i}\nMitte\nEnde\n${i % 3 ? "" : "von B\n"}`;
		}
		// Beide geändert, die eigene Änderung kam nie an
		await add("beide", { server: remote, local: (t) => t.insert(0, "von A\n") });
		want["beide.md"] = "von A\nbeide\nMitte\nEnde\nvon B\n";
		// Kam noch im Doc an, aber nicht mehr in der Datei
		await add("doc", { server: undefined, local: remote, base: "doc\nMitte\nEnde\n" });
		want["doc.md"] = "doc\nMitte\nEnde\nvon B\n";
		await add("weg", { server: remote, del: true });
		w.docs.set("s/_index", index);
		await w.store.put({ name: "s/_index", state: Y.encodeStateAsUpdate(index) });
		for (const [k, v] of Object.entries({ origin: "ich", "seq:s": 400, "stats:s": stats })) await w.store.setMeta(k, v);
		return { ...w, want };
	}
	const all = (w: { files: Map<string, File>; disk: Map<string, string> }) => Object.fromEntries([...w.files.keys()].map((p) => [p, w.disk.get(p)]));
	const subs = (sent: string[]) => sent.filter((x) => x.endsWith(" 0") && !x.includes("_index")).map((x) => x.slice(2, -2));

	it("holt Verpasstes ohne Öffnen, bringt Eigenes hoch, läuft einmal; Gelöschtes bleibt gelöscht", async () => {
		const w = await old();
		const s = await w.start();
		await recover(s);
		expect(all(w)).toEqual(w.want);
		expect(text(w.docs.get("s/beide"))).toBe(w.want["beide.md"]);
		expect(await w.store.getMeta("recovered:s")).toBe(true);
		expect(subs(w.sent)).not.toContain("weg");
		await s.stop();
		w.sent.length = 0;
		const again = await w.start();
		await recover(again);
		expect(subs(w.sent)).toEqual([]);
		await again.stop();
	});

	it("nach einem Abbruch geht es mit dem Rest weiter; ohne Antwort bleibt ein Doc offen", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const w = await old(100);
		const s = await w.start();
		const compare = s.docs.compare.bind(s.docs);
		let n = 0;
		s.docs.compare = (...a) => {
			// Verbindung weg, mitten in der zweiten Portion
			if (++n === 40) (w.conn as { status: string }).status = "offline";
			return compare(...a);
		};
		await recover(s);
		const open = (await w.store.getMeta<string[]>("recovered:s"))!;
		expect(open.length).toBeGreaterThan(50);
		expect(open.length).toBeLessThan(102);
		(w.conn as { status: string }).status = "online";
		await s.stop();
		w.sent.length = 0;
		const t = await w.start();
		const lost = t.docs.compare.bind(t.docs);
		t.docs.compare = async (id, same) => (id === open[0] ? { ok: false, stale: false } : lost(id, same));
		await recover(t);
		expect(new Set(subs(w.sent)).size).toBeLessThanOrEqual(open.length);
		expect(await w.store.getMeta("recovered:s")).toEqual([open[0]]);
		t.docs.compare = lost;
		await recover(t);
		expect(await w.store.getMeta("recovered:s")).toBe(true);
		expect(all(w)).toEqual(w.want);
		await t.stop();
	}, 30_000);

	it("Datei lässt sich nicht schreiben: nicht abgehakt", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const w = await old(3);
		const s = await w.start();
		const v = s.o.app.vault as unknown as { process: unknown };
		const process = v.process;
		v.process = async () => Promise.reject(new Error("EBUSY"));
		await recover(s);
		expect(((await w.store.getMeta<string[]>("recovered:s")) as string[]).sort()).toEqual(["beide", "doc", "n0"]);
		v.process = process;
		await recover(s);
		expect(all(w)).toEqual(w.want);
		await s.stop();
	});

	it("Nur-Lese-Gerät holt, sendet nichts und hat einen eigenen Vermerk", async () => {
		const w = await old(6);
		w.conn.welcome.spaces[0].role = "read";
		const s = await w.start();
		await recover(s);
		expect(w.disk.get("n0.md")).toBe(w.want["n0.md"]);
		expect(w.sent.filter((x) => !x.endsWith(" 0"))).toEqual([]);
		expect(await w.store.getMeta("pulled:s")).toBe(true);
		expect(await w.store.getMeta("recovered:s")).toBeUndefined();
		await s.stop();
	});

	it("neue Installation: nichts zu tun, auch nicht beim nächsten Start; nach einer alten Version dazwischen schon", async () => {
		const w = await world();
		const index = new Y.Doc();
		index.getMap("files").set("a", { path: "a.md", kind: "md", ts: 1, origin: "anderes", hash: "h" });
		w.docs.set("s/_index", index);
		w.docs.set("s/a", docOf("Text\n"));
		const s = await w.start();
		await sleep(50);
		await s.idle();
		expect(await w.store.getMeta("recovered:s")).toBe(true);
		await s.stop();
		w.sent.length = 0;
		const t = await w.start();
		await recover(t);
		expect(subs(w.sent)).toEqual([]);
		await t.stop();
		await w.store.setMeta("stats:s", { "a.md": [7, 7] });
		const u = await w.start();
		expect(await w.store.getMeta("recovered:s")).toBeUndefined();
		await u.stop();
	});

	it("Anhänge: nur, wo der Index eine andere Fassung führt als die zuletzt gesehene", async () => {
		const w = await old(1);
		const files = w.docs.get("s/_index")!.getMap("files");
		for (const [id, hash] of [["b1", "neu"], ["b2", "gleich"]]) {
			files.set(id, { path: `${id}.png`, kind: "blob", ts: 1, hash });
			w.put(`${id}.png`, "x");
		}
		const stats = (await w.store.getMeta<Record<string, [number, number]>>("stats:s"))!;
		await w.store.setMeta("stats:s", { ...stats, "b1.png": [1, 1], "b2.png": [1, 1] });
		await w.store.setMeta("blobs:s", { "b1.png": "alt", "b2.png": "gleich" });
		const s = await w.start();
		const got: unknown[] = [];
		s.blobs.fetch = async (...a) => void got.push(a);
		await recover(s);
		expect(got).toEqual([["b1.png", "neu", undefined]]);
		await s.stop();
	});
});

describe("Update kreuzt sich mit dem Abmelden", () => {
	it("Der Server meldet es nicht noch einmal (Abo galt dort noch): neu abgleichen", async () => {
		const w = await world();
		const index = new Y.Doc();
		index.getMap("files").set("a", { path: "a.md", kind: "md", ts: 1, origin: "anderes", hash: "h" });
		w.docs.set("s/_index", index);
		w.docs.set("s/a", docOf("eins\n"));
		const s = await w.start();
		await sleep(100);
		await s.idle();
		expect(w.disk.get("a.md")).toBe("eins\n");
		// Doc ist hier entladen, das Update war noch unterwegs
		s.docs.release("a", true);
		await vi.waitFor(() => expect(s.docs.isLive("a")).toBe(false), { timeout: 5000 });
		w.docs.get("s/a")!.getText("content").insert(5, "zwei\n");
		w.conn.unclaimed!("s/a");
		await vi.waitFor(() => expect(w.disk.get("a.md")).toBe("eins\nzwei\n"), { timeout: 2000 });
		await s.stop();
	}, 10_000);
});

describe("Neue Datei", () => {
	it("Inhalt vor dem Eintrag beim Server, gleich danach Geändertes im selben Doc, Gelöschtes nicht eingetragen", async () => {
		const w = await world();
		const sync = await w.start();
		const f = w.put("neu.md", "eins\n");
		w.events.get("create")!(f);
		w.put("neu.md", "eins\nzwei\n", 2);
		w.events.get("modify")!(f);
		const gone = w.put("weg.md", "weg\n");
		w.events.get("create")!(gone);
		w.files.delete("weg.md");
		w.events.get("delete")!(gone);
		await sleep(100);
		await sync.idle();
		const entries = [...w.docs.get("s/_index")!.getMap<{ path: string }>("files")];
		expect(entries.map(([, e]) => e.path)).toEqual(["neu.md"]);
		const id = entries[0][0];
		expect(text(w.docs.get(`s/${id}`))).toBe("eins\nzwei\n");
		expect(w.sent.indexOf(`s/${id} 2`)).toBeLessThan(w.sent.indexOf("s/_index 2"));
		expect(w.sent.indexOf(`s/${id} 2`)).toBeLessThan(w.sent.indexOf(`s/${id} 0`));
		expect([...w.docs.keys()].filter((k) => k !== "s/_index").length).toBe(2);
		expect((sync as unknown as { incomplete: Set<string> }).incomplete.size).toBe(0);
		await sync.stop();
	});

	it("scheitert der Sofort-Upload am lokalen Speicher, wird trotzdem eingetragen und hochgeladen", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const w = await world();
		const s = await w.start();
		const get = w.store.get.bind(w.store);
		let broken = 1;
		w.store.get = async (n: string) => (n !== "s/_index" && broken-- > 0 ? Promise.reject(new Error("IDB")) : get(n));
		w.events.get("create")!(w.put("neu.md", "eins\n"));
		await sleep(100);
		await s.idle();
		const entries = [...w.docs.get("s/_index")!.getMap<{ path: string }>("files")];
		expect(entries.map(([, e]) => e.path)).toEqual(["neu.md"]);
		expect(text(w.docs.get(`s/${entries[0][0]}`))).toBe("eins\n");
		await s.stop();
	});

	it("anderes Programm (Git, Syncthing) legt die Datei an, bevor sie geholt ist: keine doppelten Zeilen", async () => {
		// Beim Einrichten, und wenn der Eintrag schon länger bekannt ist
		for (const known of [false, true]) {
			const w = await world();
			if (known) await w.store.setMeta("seq:s", 1);
			const index = new Y.Doc();
			index.getMap("files").set("a", { path: "neu.md", kind: "md", ts: 1, origin: "anderes", hash: "h" });
			w.docs.set("s/_index", index);
			w.docs.set("s/a", docOf("Plan\nTermin am Montag um 9\n"));
			// Der Inhalt lässt auf sich warten
			const send = w.conn.send;
			const held: Parameters<typeof send>[0][] = [];
			w.conn.send = (m) => (m.doc === "s/a" && m.sub === 0 ? (held.push(m), true) : send(m));
			const starting = w.start();
			await vi.waitFor(() => expect(held.length).toBe(1), { interval: 1 });
			const now = Date.now();
			if (known) vi.spyOn(Date, "now").mockImplementation(() => now + 11_000);
			w.events.get("create")!(w.put("neu.md", "Plan\nTermin am Freitag um 14\n"));
			w.conn.send = send;
			for (const m of held) send(m);
			const s = await starting;
			await sleep(100);
			await s.idle();
			expect(text(w.docs.get("s/a"))).toBe("Plan\nTermin am Freitag um 14\n");
			vi.restoreAllMocks();
			await s.stop();
		}
	});

	it("Eintrag eines anderen Geräts ist schon da, die Datei noch nicht: selbst angelegt → beide Fassungen bleiben", async () => {
		const w = await world();
		// Schon eingerichtet; der Eintrag kommt mit dem Verbinden
		await w.store.setMeta("seq:s", 1);
		const index = new Y.Doc();
		index.getMap("files").set("a", { path: "neu.md", kind: "md", ts: 1, origin: "anderes", hash: "h" });
		w.docs.set("s/_index", index);
		w.docs.set("s/a", docOf("von A\n"));
		const starting = w.start();
		await vi.waitFor(() => expect(w.events.get("create")).toBeDefined(), { interval: 0 });
		w.events.get("create")!(w.put("neu.md", "von B\n"));
		const s = await starting;
		await sleep(100);
		await s.idle();
		const t = text(w.docs.get("s/a"))!;
		expect(t.split("\n").sort()).toEqual(["", "von A", "von B"]);
		expect(w.disk.get("neu.md")).toBe(t);
		await s.stop();
	});

	it("lokale Datenbank verloren: leicht abweichende Notizen werden nicht verdoppelt", async () => {
		const w = await world();
		const index = new Y.Doc();
		for (let i = 0; i < 20; i++) {
			index.getMap("files").set(`a${i}`, { path: `${i}.md`, kind: "md", ts: 1, origin: "ich-früher", hash: "h" });
			w.docs.set(`s/a${i}`, docOf(`Kopf\nZeile ${i}\nEnde\n`));
			w.put(`${i}.md`, `Kopf\nZeile ${i} geändert\nEnde\n`);
		}
		w.docs.set("s/_index", index);
		const s = await w.start();
		await sleep(100);
		await s.idle();
		for (let i = 0; i < 20; i++) expect(text(w.docs.get(`s/a${i}`))).toBe(`Kopf\nZeile ${i} geändert\nEnde\n`);
		await s.stop();
	});

	it("lehnt der Server den Inhalt ab, bleibt er vorgemerkt", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const w = await world();
		const sync = await w.start();
		const h = w.conn.send;
		const reg = w.conn.register;
		const hs = new Map<string, { onError(c: number, m: string): void }>();
		w.conn.register = (k: string, x: never) => (hs.set(k, x), reg(k, x));
		w.conn.send = (m) => {
			if (m.type === 2 && m.sub === 2 && m.doc !== "s/_index") return setTimeout(() => hs.get(m.doc)?.onError(500, "voll"), 1), true;
			return h(m);
		};
		w.events.get("create")!(w.put("neu.md", "eins\n"));
		await sleep(50);
		expect(((await w.store.getMeta<string[]>("dirty:s")) ?? []).length).toBe(1);
		await sync.stop();
	});
});
