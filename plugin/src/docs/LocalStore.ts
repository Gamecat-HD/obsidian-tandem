/**
 * Lokaler Offline-Speicher (IndexedDB, eine Datenbank pro Vault):
 * - `docs`: pro Doc der zusammengeführte Yjs-Zustand und `base` = Dateiinhalt, der zuletzt mit
 *   dem Doc übereinstimmte (Grundlage für den Diff, wenn die Datei offline geändert wurde).
 * - `meta`: kleine Werte (z. B. letzte Sequenznummer pro Space).
 */
export interface StoredDoc {
	name: string;
	state: Uint8Array;
	/** Text (md) bzw. Hash (ink/blob), der zuletzt auf der Platte mit dem Doc übereinstimmte. */
	base?: string;
	/** Zeitpunkt der letzten lokalen (nicht vom Server stammenden) Änderung. */
	edited?: number;
	/** Verschlüsselte Spaces: gelesene Log-Position + noch unbestätigte lokale Updates. */
	e2ee?: { cursor: number; pending?: Uint8Array };
}

function req<T>(r: IDBRequest<T>): Promise<T> {
	return new Promise((ok, fail) => {
		r.onsuccess = () => ok(r.result);
		r.onerror = () => fail(r.error);
	});
}

export class LocalStore {
	private db: IDBDatabase | null = null;
	/** Vorhandene Schlüssel im ObjectStore `docs` – spart bei fehlenden Docs komplette IDB-Transaktionen. */
	private keys: Set<string> | null = null;
	/** Im selben Tick anfallende Schreibvorgänge in eine einzelne IDB-Transaktion zusammenfassen. */
	private pendingPuts = new Map<string, { doc: StoredDoc; waiters: [() => void, (e: unknown) => void][] }>();
	private flushScheduled = false;
	constructor(readonly dbName: string) {}

	async open(): Promise<void> {
		if (this.db) return;
		const r = indexedDB.open(this.dbName, 1);
		r.onupgradeneeded = () => {
			const db = r.result;
			if (!db.objectStoreNames.contains("docs")) db.createObjectStore("docs", { keyPath: "name" });
			if (!db.objectStoreNames.contains("meta")) db.createObjectStore("meta");
		};
		this.db = await req(r);
		const all = (await req(this.store("docs", "readonly").getAllKeys())) as string[];
		this.keys = new Set(all);
	}

	close() {
		this.db?.close();
		this.db = null;
		this.keys = null;
		this.pendingPuts.clear();
		this.flushScheduled = false;
	}

	private store(name: "docs" | "meta", mode: IDBTransactionMode) {
		if (!this.db) throw new Error("LocalStore nicht geöffnet");
		return this.db.transaction(name, mode).objectStore(name);
	}

	/** Schnelle In-Memory-Prüfung, ob ein Doc überhaupt lokal gespeichert ist. */
	has(name: string): boolean {
		return this.pendingPuts.has(name) || (this.keys ? this.keys.has(name) : true);
	}

	async get(name: string): Promise<StoredDoc | undefined> {
		const queued = this.pendingPuts.get(name);
		if (queued) return queued.doc;
		if (this.keys && !this.keys.has(name)) return undefined;
		return req(this.store("docs", "readonly").get(name)) as Promise<StoredDoc | undefined>;
	}

	/** Prüft für viele Docs in einer einzigen IDB-Transaktion, welche bereits eine Grundlage (`base`) haben. */
	async hasBaseMany(names: string[]): Promise<string[]> {
		const out: string[] = [];
		const toRead: string[] = [];
		for (const name of names) {
			const queued = this.pendingPuts.get(name);
			if (queued) {
				if (queued.doc.base !== undefined) out.push(name);
				continue;
			}
			if (this.keys && !this.keys.has(name)) continue;
			toRead.push(name);
		}
		if (!toRead.length) return out;
		const os = this.store("docs", "readonly");
		const recs = await Promise.all(toRead.map((n) => req(os.get(n)) as Promise<StoredDoc | undefined>));
		for (let i = 0; i < toRead.length; i++) if (recs[i]?.base !== undefined) out.push(toRead[i]);
		return out;
	}

	put(doc: StoredDoc): Promise<void> {
		if (!this.db) return Promise.reject(new Error("LocalStore nicht geöffnet"));
		this.keys?.add(doc.name);
		return new Promise<void>((ok, fail) => {
			let entry = this.pendingPuts.get(doc.name);
			if (entry) {
				entry.doc = doc;
				entry.waiters.push([ok, fail]);
			} else {
				this.pendingPuts.set(doc.name, { doc, waiters: [[ok, fail]] });
			}
			if (!this.flushScheduled) {
				this.flushScheduled = true;
				queueMicrotask(() => this.flushPuts());
			}
		});
	}

	private flushPuts() {
		this.flushScheduled = false;
		if (!this.pendingPuts.size) return;
		const batch = [...this.pendingPuts.values()];
		this.pendingPuts.clear();
		if (!this.db) {
			const err = new Error("LocalStore nicht geöffnet");
			for (const b of batch) for (const [, fail] of b.waiters) fail(err);
			return;
		}
		try {
			const tx = this.db.transaction("docs", "readwrite");
			const os = tx.objectStore("docs");
			for (const b of batch) os.put(b.doc);
			tx.oncomplete = () => {
				for (const b of batch) for (const [ok] of b.waiters) ok();
			};
			tx.onerror = tx.onabort = () => {
				for (const b of batch) for (const [, fail] of b.waiters) fail(tx.error);
			};
		} catch (e) {
			for (const b of batch) for (const [, fail] of b.waiters) fail(e);
		}
	}

	async delete(name: string): Promise<void> {
		const queued = this.pendingPuts.get(name);
		if (queued) {
			this.pendingPuts.delete(name);
			for (const [ok] of queued.waiters) ok();
		}
		this.keys?.delete(name);
		await req(this.store("docs", "readwrite").delete(name));
	}

	async getMeta<T>(key: string): Promise<T | undefined> {
		return req(this.store("meta", "readonly").get(key)) as Promise<T | undefined>;
	}

	async setMeta(key: string, value: unknown): Promise<void> {
		await req(this.store("meta", "readwrite").put(value, key));
	}

	/** Wie `setMeta`, wartet aber, bis der Wert sicher gespeichert ist – für Werte, die einen Absturz überstehen müssen. */
	async setMetaDurable(key: string, value: unknown): Promise<void> {
		if (!this.db) throw new Error("LocalStore nicht geöffnet");
		const tx = this.db.transaction("meta", "readwrite", { durability: "strict" });
		tx.objectStore("meta").put(value, key);
		await new Promise<void>((ok, fail) => {
			tx.oncomplete = () => ok();
			tx.onerror = tx.onabort = () => fail(tx.error);
		});
	}

	/** Alles löschen (Space wechseln / Neu einrichten). */
	async clear(): Promise<void> {
		for (const b of this.pendingPuts.values()) for (const [ok] of b.waiters) ok();
		this.pendingPuts.clear();
		this.keys?.clear();
		if (!this.db) throw new Error("LocalStore nicht geöffnet");
		const tx = this.db.transaction(["docs", "meta"], "readwrite");
		tx.objectStore("docs").clear();
		tx.objectStore("meta").clear();
		await new Promise<void>((ok, fail) => {
			tx.oncomplete = () => ok();
			tx.onerror = tx.onabort = () => fail(tx.error);
		});
	}
}
