import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

vi.stubGlobal("window", globalThis);
const { DocManager } = await import("./DocManager");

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

	it("speichert unverändertes Doc beim Entladen nicht doppelt und ignoriert identisches setBase", async () => {
		vi.useFakeTimers();
		const store = memStore({ "s/x": stored("Hallo") });
		const dm = new DocManager(fakeConn("offline") as never, store as never, "s");
		await dm.withDoc("x", (_s, l) => {
			l.setBase("Hallo"); // identisch → kein Speichern
		});
		await vi.advanceTimersByTimeAsync(5000);
		expect(store.puts).toEqual([]);

		await dm.withDoc("x", (s, l) => {
			s.doc.getText("content").insert(5, "!");
			l.setBase("Hallo!");
		});
		await vi.advanceTimersByTimeAsync(400);
		expect(store.puts).toEqual(["s/x"]);
		// Nach RELEASE_DELAY (3 s) darf kein zweites Speichern passieren.
		await vi.advanceTimersByTimeAsync(5000);
		expect(store.puts).toEqual(["s/x"]);
		await dm.destroy();
		vi.useRealTimers();
	});

	it("skipSync wartet nicht auf Step2 und sendet Updates sofort", async () => {
		const store = memStore();
		const conn = fakeConn("online");
		const dm = new DocManager(conn as never, store as never, "s");
		await dm.withDoc(
			"neu",
			(s, l) => {
				s.doc.getText("content").insert(0, "Sofort");
				l.setBase("Sofort");
			},
			5000,
			{ reconciles: true, skipSync: true },
		);
		expect(conn.sent.some((m) => m.doc === "s/neu" && m.sub === 2)).toBe(true);
		await dm.destroy();
	});
});
