import "fake-indexeddb/auto";
import { describe, expect, it, vi } from "vitest";
import { LocalStore, type StoredDoc } from "./LocalStore";

const doc = (name: string, base: string): StoredDoc => ({ name, state: new Uint8Array([1, 2, 3]), base });
let n = 0;
async function open() {
	const s = new LocalStore(`test-${n++}`);
	await s.open();
	return s;
}

describe("LocalStore: gebündelte Zugriffe", () => {
	it("viele gleichzeitige Schreib- und Lesezugriffe teilen sich wenige Transaktionen", async () => {
		const s = await open();
		const tx = vi.spyOn(IDBDatabase.prototype, "transaction");
		await Promise.all(Array.from({ length: 200 }, (_, i) => s.put(doc(`d${i}`, `t${i}`))));
		const got = await Promise.all(Array.from({ length: 200 }, (_, i) => s.get(`d${i}`)));
		expect(got.map((d) => d?.base)).toEqual(Array.from({ length: 200 }, (_, i) => `t${i}`));
		expect(tx.mock.calls.length).toBeLessThanOrEqual(4);
		tx.mockRestore();
		s.close();
	});

	it("Lesen sieht immer den zuletzt übergebenen Stand, auch vor dem Schreiben", async () => {
		const s = await open();
		const writes = [s.put(doc("a", "1")), s.put(doc("b", "1")), s.put(doc("a", "2")), s.put(doc("a", "3"))];
		expect((await s.get("a"))?.base).toBe("3");
		await Promise.all(writes);
		expect((await s.get("a"))?.base).toBe("3");
		expect((await s.get("b"))?.base).toBe("1");
		s.close();
	});

	it("Löschen nach wartendem Schreiben löscht, Schließen verliert nichts Wartendes", async () => {
		const s = await open();
		void s.put(doc("x", "1"));
		void s.put(doc("a", "1"));
		await s.delete("a");
		expect(await s.get("a")).toBeUndefined();
		const last = [s.put(doc("y", "1")), s.put(doc("z", "1"))];
		s.close();
		await Promise.all(last);
		const again = new LocalStore(s.dbName);
		await again.open();
		expect((await again.get("z"))?.base).toBe("1");
		again.close();
	});

	it("ein nicht speicherbarer Eintrag reißt die anderen nicht mit", async () => {
		const s = await open();
		const first = s.put(doc("ok0", "1"));
		const bad = s.put({ ...doc("bad", "1"), edited: (() => {}) as never });
		const good = s.put(doc("ok1", "1"));
		await first;
		await expect(bad).rejects.toBeDefined();
		await good;
		expect((await s.get("ok1"))?.base).toBe("1");
		s.close();
	});

	it("sieht, was eine zweite Instanz auf derselben Datenbank schreibt", async () => {
		const a = await open();
		const b = new LocalStore(a.dbName);
		await b.open();
		expect(await a.get("neu")).toBeUndefined();
		await b.put(doc("neu", "1"));
		expect((await a.get("neu"))?.base).toBe("1");
		a.close();
		b.close();
	});

	it("Einzelnes sofort, kleckerweise Kommendes in wenigen Transaktionen", async () => {
		const a = await open();
		const db = (a as unknown as { db: IDBDatabase }).db;
		const modes: string[] = [];
		const tx = db.transaction.bind(db);
		db.transaction = (...x: Parameters<typeof tx>) => (modes.push(x[1] ?? ""), tx(...x));
		const all: Promise<unknown>[] = [a.put(doc("d0", "0")), a.get("x0")];
		expect(modes).toEqual(["readwrite", "readonly"]);
		for (let i = 1; i <= 40; i++) {
			all.push(a.put(doc(`d${i}`, `${i}`)), a.get(`x${i}`));
			await new Promise((ok) => setTimeout(ok, 1));
		}
		await Promise.all(all);
		expect(modes.filter((m) => m === "readwrite").length).toBeLessThan(10);
		expect(modes.filter((m) => m === "readonly").length).toBeLessThan(30);
		expect((await a.get("d40"))?.base).toBe("40");
		// Auf Wunsch sofort, ohne den Mindestabstand
		void a.put(doc("f0", "0"));
		await a.get("f0");
		await a.put(doc("f1", "1"));
		const before = modes.length;
		const now = a.put(doc("f2", "2"));
		expect(modes.length).toBe(before);
		a.flush();
		expect(modes.length).toBe(before + 1);
		await now;
		// Wartendes geht beim Schließen nicht verloren
		void a.put(doc("e1", "1")).catch(() => {});
		const last = a.put(doc("e2", "2"));
		a.close();
		await last;
		const b = new LocalStore(a.dbName);
		await b.open();
		expect((await b.get("e2"))?.base).toBe("2");
		b.close();
	});
});
