import "fake-indexeddb/auto";
import { describe, expect, it } from "vitest";
import { LocalStore } from "./LocalStore";

describe("LocalStore", () => {
	it("bündelt gleichzeitige puts, liefert noch wartende Werte sofort und prüft hasBaseMany", async () => {
		const store = new LocalStore(`test-ls-${Math.random()}`);
		await store.open();
		expect(store.has("s/a")).toBe(false);
		expect(await store.get("s/a")).toBeUndefined();

		const p1 = store.put({ name: "s/a", state: new Uint8Array([1]), base: "A" });
		const p2 = store.put({ name: "s/b", state: new Uint8Array([2]) });
		const p3 = store.put({ name: "s/a", state: new Uint8Array([3]), base: "A2" });
		// Read-your-own-writes schon vor Abschluss der gebündelten Transaktion
		expect((await store.get("s/a"))?.base).toBe("A2");
		expect(store.has("s/a")).toBe(true);
		await Promise.all([p1, p2, p3]);

		expect(await store.hasBaseMany(["s/a", "s/b", "s/missing"])).toEqual(["s/a"]);
		await store.delete("s/a");
		expect(store.has("s/a")).toBe(false);
		expect(await store.get("s/a")).toBeUndefined();

		// Neu öffnen liest Schlüsselbestand aus IndexedDB
		store.close();
		await store.open();
		expect(store.has("s/b")).toBe(true);
		expect(store.has("s/a")).toBe(false);
		await store.clear();
		expect(store.has("s/b")).toBe(false);
		store.close();
	});
});
