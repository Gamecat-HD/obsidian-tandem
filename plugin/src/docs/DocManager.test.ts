import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

vi.stubGlobal("window", globalThis);
const { DocManager } = await import("./DocManager");
const { DocSession } = await import("./DocSession");

type Handler = { onSync(sub: number, data: Uint8Array): void };

/** Verbindung ohne Netz: merkt sich die Handler, damit der Test Server-Nachrichten einspielen kann. */
function fakeConn(status: "online" | "offline" = "online") {
	const handlers = new Map<string, Handler>();
	const sent: { type: number; doc?: string; sub?: number }[] = [];
	return {
		status,
		handlers,
		sent,
		register: (name: string, h: Handler) => void handlers.set(name, h),
		unregister: (name: string) => void handlers.delete(name),
		onStatus: () => () => {},
		roundtrip: async () => true,
		send: (m: { type: number; doc?: string; sub?: number }) => {
			sent.push(m);
			return true;
		},
	};
}

function memStore(docs: Record<string, { name: string; state: Uint8Array; base?: string }> = {}) {
	const puts: string[] = [];
	return {
		puts,
		get: async (name: string) => docs[name],
		put: async (d: { name: string; state: Uint8Array; base?: string }) => {
			puts.push(d.name);
			docs[d.name] = d;
		},
		getMeta: async () => undefined,
		setMeta: async () => {},
	};
}

function stored(text: string) {
	const d = new Y.Doc();
	d.getText("content").insert(0, text);
	return { name: "s/x", state: Y.encodeStateAsUpdate(d), base: text };
}

const SYNC_STEP2 = 1;

describe("DocManager", () => {
	it("speichert den gerade geladenen Stand nicht erneut", async () => {
		vi.useFakeTimers();
		const store = memStore({ "s/x": stored("Hallo") });
		const dm = new DocManager(fakeConn("offline") as never, store as never, "s");
		const s = await dm.acquire("x");
		expect(s.doc.getText("content").toString()).toBe("Hallo");
		await vi.advanceTimersByTimeAsync(5000);
		expect(store.puts).toEqual([]);
		s.doc.getText("content").insert(5, "!");
		await vi.advanceTimersByTimeAsync(1000);
		expect(store.puts).toEqual(["s/x"]);
		await dm.destroy();
		vi.useRealTimers();
	});

	it("speichert Docs, deren Kodieren lange dauert, seltener (höchstens alle 4 s)", async () => {
		vi.useFakeTimers();
		const store = memStore({ "s/x": stored("Hallo") });
		const dm = new DocManager(fakeConn("offline") as never, store as never, "s");
		const s = await dm.acquire("x");
		const text = s.doc.getText("content");
		text.insert(0, "a");
		await vi.advanceTimersByTimeAsync(400);
		expect(store.puts.length).toBe(1);
		// Kodieren „dauert“ ab jetzt 100 ms → nächstes Speichern frühestens nach 2,5 s
		let t = 0;
		const now = vi.spyOn(performance, "now").mockImplementation(() => (t += 100));
		text.insert(0, "b");
		await vi.advanceTimersByTimeAsync(400);
		expect(store.puts.length).toBe(2);
		text.insert(0, "c");
		await vi.advanceTimersByTimeAsync(2000);
		expect(store.puts.length).toBe(2);
		await vi.advanceTimersByTimeAsync(600);
		expect(store.puts.length).toBe(3);
		// Beim Wechsel in den Hintergrund sofort
		text.insert(0, "d");
		await dm.flushAllPersists();
		expect(store.puts.length).toBe(4);
		now.mockRestore();
		await dm.destroy();
		vi.useRealTimers();
	});

	it("Laden meldet onRemoteUpdate – außer während eines Abgleichs (withDoc mit reconciles)", async () => {
		const store = memStore({ "s/x": stored("Hallo") });
		const conn = fakeConn("offline");
		const dm = new DocManager(conn as never, store as never, "s");
		const seen: string[] = [];
		dm.onRemoteUpdate = (id) => seen.push(id);
		await dm.withDoc("x", () => {}, 10, { reconciles: true });
		expect(seen).toEqual([]);
		await dm.destroy();

		const dm2 = new DocManager(conn as never, memStore({ "s/x": stored("Hallo") }) as never, "s");
		const seen2: string[] = [];
		dm2.onRemoteUpdate = (id) => seen2.push(id);
		await dm2.acquire("x");
		expect(seen2).toEqual(["x"]);
		await dm2.destroy();
	});

	it("fremde Änderung vor dem Arbeitsschritt still, danach gemeldet", async () => {
		const rec = stored("Hallo");
		const store = memStore({ "s/x": rec });
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, store as never, "s");
		const seen: string[] = [];
		dm.onRemoteUpdate = (id) => seen.push(id);
		const remote = new Y.Doc();
		Y.applyUpdate(remote, rec.state);
		const edit = (t: string) => {
			const sv = Y.encodeStateVector(remote);
			remote.getText("content").insert(0, t);
			return Y.encodeStateAsUpdate(remote, sv);
		};
		const run = dm.withDoc(
			"x",
			async (s) => {
				// Abgleich hat den Server-Stand (Step2) schon gesehen
				expect(s.doc.getText("content").toString()).toBe("A Hallo");
				expect(seen).toEqual([]);
				// Während des Arbeitsschritts eintreffend → muss einen weiteren Abgleich auslösen
				conn.handlers.get("s/x")!.onSync(2, edit("B "));
			},
			2000,
			{ reconciles: true },
		);
		await vi.waitFor(() => expect(conn.handlers.get("s/x")).toBeDefined());
		await vi.waitFor(() => expect(conn.sent.some((m) => m.doc === "s/x" && m.sub === 0)).toBe(true));
		conn.handlers.get("s/x")!.onSync(SYNC_STEP2, edit("A "));
		await run;
		expect(seen).toEqual(["x"]);
		await dm.destroy();
	});

	it("abonniert erst mit geladenem Stand: offline Geändertes geht beim Verbinden wirklich raus", async () => {
		const rec = stored("Hallo offline");
		let load!: () => void;
		const store = { ...memStore({ "s/x": rec }), get: () => new Promise((ok) => (load = () => ok(rec))) };
		const conn = fakeConn("online");
		const answers: string[] = [];
		conn.send = (m: { type: number; doc?: string; sub?: number; data?: Uint8Array }) => {
			conn.sent.push(m);
			if (m.sub === SYNC_STEP2) {
				const d = new Y.Doc();
				Y.applyUpdate(d, m.data!);
				answers.push(d.getText("content").toString());
			}
			return true;
		};
		const dm = new DocManager(conn as never, store as never, "s");
		const got = dm.acquire("x");
		await Promise.resolve();
		// Ein schneller Server könnte jetzt schon antworten – es darf noch kein Abo geben.
		expect(conn.sent).toEqual([]);
		load();
		await got;
		expect(conn.sent.map((m) => m.sub)).toEqual([0]);
		conn.handlers.get("s/x")!.onSync(SYNC_STEP2, Y.encodeStateAsUpdate(new Y.Doc()));
		conn.handlers.get("s/x")!.onSync(0, Y.encodeStateVector(new Y.Doc()));
		expect(answers).toEqual(["Hallo offline"]);
		await dm.destroy();
	});

	it("Freigeben: während des Speicherns erneut gebraucht → dasselbe Doc, keine zweite Session", async () => {
		vi.useFakeTimers();
		const base = memStore({ "s/x": stored("Hallo") });
		const waiting: (() => void)[] = [];
		const store = { ...base, put: (d: never) => new Promise<void>((ok) => waiting.push(() => void base.put(d).then(ok))) };
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, store as never, "s");
		const s1 = await dm.acquire("x");
		s1.doc.getText("content").insert(0, "neu ");
		dm.release("x", true);
		await vi.advanceTimersByTimeAsync(0);
		expect(waiting.length).toBe(1);
		const s2 = await dm.acquire("x");
		expect(s2).toBe(s1);
		waiting.shift()!();
		await vi.advanceTimersByTimeAsync(10);
		expect(conn.handlers.has("s/x")).toBe(true);
		expect(s2.doc.getText("content").toString()).toBe("neu Hallo");
		dm.release("x", true);
		await vi.advanceTimersByTimeAsync(0);
		expect(dm.isLive("x")).toBe(false);
		await dm.destroy();
		vi.useRealTimers();
	});

	it("Abgleich: Stand und Grundlage in einem Schreibvorgang, Unverändertes gar nicht", async () => {
		vi.useFakeTimers();
		const store = memStore({ "s/x": stored("Hallo") });
		const dm = new DocManager(fakeConn("offline") as never, store as never, "s");
		await dm.withDoc("x", (s, l) => {
			s.doc.getText("content").insert(0, "neu ");
			l.setBase("neu Hallo");
			expect(l.base).toBe("neu Hallo");
		});
		await vi.advanceTimersByTimeAsync(5000);
		expect(store.puts).toEqual(["s/x"]);
		await dm.withDoc("x", (_s, l) => l.setBase("neu Hallo"));
		await vi.advanceTimersByTimeAsync(5000);
		expect(store.puts).toEqual(["s/x"]);
		await dm.destroy();
		vi.useRealTimers();
	});

	describe("Ablehnung durch den Server", () => {
		type H = Handler & { onError(code: number, msg: string): void; onELog(t: number, r: []): void; onEAck(id: number): void };
		/** Beantwortet Abos; die Ablehnung des Hochgeladenen (`reject`) kommt erst mit dem Pong. */
		function server(reject: { code: number } | null) {
			const conn = fakeConn("online");
			const st = { reject, got: [] as string[], refused: "" };
			const h = (n: string) => conn.handlers.get(n) as H;
			conn.send = ((m: { type: number; doc: string; sub?: number; data: Uint8Array }) => {
				if (m.sub === 0)
					queueMicrotask(() => {
						h(m.doc)?.onSync(SYNC_STEP2, Y.encodeStateAsUpdate(new Y.Doc()));
						h(m.doc)?.onSync(0, Y.encodeStateVector(new Y.Doc()));
					});
				else if (m.sub !== undefined) {
					if (st.reject) st.refused = m.doc;
					else st.got.push(m.doc);
				}
				return true;
			}) as never;
			conn.roundtrip = async () => {
				if (st.refused && st.reject) h(st.refused)?.onError(st.reject.code, "nein");
				st.refused = "";
				return true;
			};
			return { conn, st };
		}
		for (const code of [500, 403])
			it(`${code} beim Hochladen: bleibt vorgemerkt und geht später hoch`, async () => {
				vi.useFakeTimers();
				vi.spyOn(console, "warn").mockImplementation(() => {});
				const meta: Record<string, unknown> = { "dirty:s": ["x"] };
				const store = { ...memStore({ "s/x": stored("offline") }), getMeta: async (k: string) => meta[k], setMeta: async (k: string, v: unknown) => void (meta[k] = v) };
				const { conn, st } = server({ code });
				const dm = new DocManager(conn as never, store as never, "s");
				const flushed = dm.flushDirty();
				await vi.advanceTimersByTimeAsync(100);
				await flushed;
				expect(meta["dirty:s"]).toEqual(["x"]);
				const compared = dm.compare("x", (d, base) => d.getText("content").toString() === base);
				await vi.advanceTimersByTimeAsync(1000);
				expect(await compared).toEqual({ ok: false, stale: false });
				st.reject = null;
				await vi.advanceTimersByTimeAsync(120_000);
				expect(st.got).toContain("s/x");
				expect(meta["dirty:s"]).toEqual([]);
				await dm.destroy();
				vi.restoreAllMocks();
				vi.useRealTimers();
			});

		it("verschlüsselt: 403 verwirft Unbestätigtes nicht, spätere Bestätigungen treffen nicht das falsche Paket", async () => {
			vi.spyOn(console, "warn").mockImplementation(() => {});
			const key = { sealDoc: async (_n: string, u: Uint8Array) => u, openDoc: async (_n: string, u: Uint8Array) => u };
			const conn = fakeConn("online");
			const s = new DocSession(conn as never, "s/x", new Y.Doc(), { key: key as never });
			const h = conn.handlers.get("s/x") as H;
			const tick = () => new Promise((ok) => setTimeout(ok, 5));
			h.onELog(0, []);
			await tick();
			s.doc.getText("content").insert(0, "eins");
			s.doc.getText("content").insert(4, " zwei");
			await tick();
			h.onError(403, "kein Zugriff");
			h.onEAck(1);
			await tick();
			const d = new Y.Doc();
			Y.applyUpdate(d, s.e2eeState()!.pending!);
			expect(d.getText("content").toString()).toBe("eins zwei");
			// Neues Abo: alles geht erneut raus und ist dann erledigt
			// … aber erst, wenn alle Antworten auf früher Gesendetes da sind
			let pong!: (ok: boolean) => void;
			conn.roundtrip = () => new Promise((ok) => (pong = ok));
			const before = conn.sent.length;
			void s.resubscribe();
			await tick();
			expect(conn.sent.length).toBe(before);
			h.onEAck(2);
			pong(true);
			await tick();
			expect(conn.sent.length).toBe(before + 1);
			expect(s.e2eeState()!.pending).toBeDefined();
			h.onELog(1, []);
			await tick();
			h.onEAck(2);
			await tick();
			expect(s.e2eeState()!.pending).toBeUndefined();
			s.destroy();
			vi.restoreAllMocks();
		});
	});

	it("im selben Moment Entstandenes geht als ein Paket raus; reißt die Verbindung vorher ab, bleibt es vorgemerkt", async () => {
		const conn = fakeConn("online");
		const meta: Record<string, unknown> = {};
		const store = { ...memStore(), getMeta: async (k: string) => meta[k], setMeta: async (k: string, v: unknown) => void (meta[k] = v) };
		const dm = new DocManager(conn as never, store as never, "s");
		const s = await dm.acquire("x");
		const before = conn.sent.length;
		s.doc.getText("content").insert(0, "eins");
		s.doc.getMap("autor").set("a", 1);
		await Promise.resolve();
		expect(conn.sent.length).toBe(before + 1);
		const d = new Y.Doc();
		Y.applyUpdate(d, conn.sent[before].data);
		expect([d.getText("content").toString(), d.getMap("autor").get("a")]).toEqual(["eins", 1]);
		s.doc.getText("content").insert(0, "null ");
		(conn as { send: unknown }).send = () => false;
		await new Promise((ok) => setTimeout(ok, 5));
		expect(meta["dirty:s"]).toEqual(["x"]);
		dm.release("x");
		void dm.destroy();
	});

	it("verschlüsselt: Bestätigung kleiner Updates hakt ein gleich danach gesendetes großes nicht ab", async () => {
		const key = { sealDoc: async (_n: string, u: Uint8Array) => u, openDoc: async (_n: string, u: Uint8Array) => u };
		const conn = fakeConn("online");
		const { DocSession } = await import("./DocSession");
		const s = new DocSession(conn as never, "s/x", new Y.Doc(), { key: key as never });
		const h = conn.handlers.get("s/x") as unknown as { onELog(t: number, r: unknown[]): void; onEAck(id: number): void };
		const wait = () => new Promise((ok) => setTimeout(ok, 5));
		h.onELog(0, []);
		await wait();
		s.doc.getText("content").insert(0, "klein");
		s.doc.getText("content").insert(5, "x".repeat(100_000));
		await wait();
		expect(conn.sent.filter((m) => m.type === 12).length).toBe(2);
		h.onEAck(1);
		await wait();
		expect(s.e2eeState()!.pending!.length).toBeGreaterThan(100_000);
		h.onEAck(2);
		await wait();
		expect(s.e2eeState()!.pending).toBeUndefined();
		s.destroy();
	});

	it("zwei überlappende Neuabos: nur eines geht raus, beide warten auf dessen Antwort", async () => {
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, memStore() as never, "s");
		const s = await dm.acquire("x");
		const h = conn.handlers.get("s/x")!;
		const pongs: ((ok: boolean) => void)[] = [];
		const tick = () => new Promise((ok) => setTimeout(ok, 5));
		(conn as { roundtrip?: unknown }).roundtrip = () => new Promise((ok) => pongs.push(ok));
		const before = conn.sent.length;
		let done = 0;
		void s.resubscribe().then(() => done++);
		void s.resubscribe().then(() => done++);
		expect(pongs.length).toBe(1);
		pongs[0](true);
		await tick();
		// Abo unterwegs, Antwort steht aus: auch jetzt kein weiteres
		void s.resubscribe().then(() => done++);
		await tick();
		expect(pongs.length).toBe(1);
		expect(conn.sent.length).toBe(before + 1);
		expect(done).toBe(0);
		h.onSync(1, Y.encodeStateAsUpdate(new Y.Doc()));
		await tick();
		expect(done).toBe(3);
		// Danach wieder möglich
		void s.resubscribe();
		expect(pongs.length).toBe(2);
		pongs[1](false);
		dm.release("x");
		void dm.destroy();
	});

	it("Lesefehler beim Laden blockiert das Doc nicht bis zum Neustart", async () => {
		const base = memStore({ "s/x": stored("Hallo") });
		let broken = true;
		const store = { ...base, get: async (n: string) => (broken ? Promise.reject(new Error("IDB")) : base.get(n)) };
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, store as never, "s");
		await expect(dm.withDoc("x", () => {})).rejects.toThrow("IDB");
		expect(dm.isLive("x")).toBe(false);
		expect(conn.handlers.size).toBe(0);
		broken = false;
		expect((await dm.acquire("x")).doc.getText("content").toString()).toBe("Hallo");
		await dm.destroy();
	});

	it("flushAllPersists wartet auf laufende Schreibvorgänge und meldet Fehler", async () => {
		vi.spyOn(console, "warn").mockImplementation(() => {});
		const base = memStore({ "s/x": stored("Hallo") });
		let finish!: (e?: Error) => void;
		const store = { ...base, put: () => new Promise<void>((ok, fail) => (finish = (e) => (e ? fail(e) : ok()))) };
		const dm = new DocManager(fakeConn("offline") as never, store as never, "s");
		const s = await dm.acquire("x");
		s.doc.getText("content").insert(0, "a");
		const first = dm.flushPersist("x");
		await new Promise((ok) => setTimeout(ok, 5));
		let done = false;
		const all = dm.flushAllPersists().then(() => (done = true));
		await new Promise((ok) => setTimeout(ok, 5));
		expect(done).toBe(false);
		finish();
		await Promise.all([first, all]);
		s.doc.getText("content").insert(0, "b");
		const failing = dm.flushAllPersists();
		await new Promise((ok) => setTimeout(ok, 5));
		finish(new Error("voll"));
		await expect(failing).rejects.toThrow("voll");
		void dm.destroy();
		await new Promise((ok) => setTimeout(ok, 5));
		finish();
		vi.restoreAllMocks();
	});

	it("neues Doc: Inhalt geht vor dem Abo raus, ohne auf den Server zu warten, und wird mit Grundlage gespeichert", async () => {
		vi.useFakeTimers();
		const store = memStore();
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, store as never, "s");
		const fill = (t: string) => (d: Y.Doc) => (d.getText("content").insert(0, t), t);
		await dm.seed("neu", fill("Sofort"));
		expect(conn.sent.map((m) => m.sub)).toEqual([2, 0]);
		await vi.advanceTimersByTimeAsync(400);
		expect((await store.get("s/neu")).base).toBe("Sofort");
		// Antwortet der Server nicht, stauen sich nicht beliebig viele Abos an (sein Sendekanal ist begrenzt).
		let done = 0;
		for (let i = 0; i < 300; i++) void dm.seed(`n${i}`, fill("x")).then(() => done++);
		await vi.advanceTimersByTimeAsync(50);
		expect(done).toBeLessThanOrEqual(128);
		await vi.advanceTimersByTimeAsync(60_000);
		expect(done).toBe(300);
		void dm.destroy();
		await vi.advanceTimersByTimeAsync(1000);
		vi.useRealTimers();
	});
});
