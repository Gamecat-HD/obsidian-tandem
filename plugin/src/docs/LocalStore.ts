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

interface Waiting<T> {
	ok(v: T): void;
	fail(e: unknown): void;
}

/** Mindestabstand zweier Transaktionen auf `docs` (ms). */
const GET_EVERY = 8;
const PUT_EVERY = 50;

/**
 * Zugriffe auf `docs` werden gebündelt: Der erste läuft sofort, alles, was währenddessen oder kurz danach dazukommt, teilt
 * sich die nächste Transaktion. Bei Tausenden Docs kostet sonst das Öffnen der Transaktionen mehr als die Daten.
 */
export class LocalStore {
	private db: IDBDatabase | null = null;
	private gets: ({ name: string } & Waiting<StoredDoc | undefined>)[] = [];
	private puts = new Map<string, { doc: StoredDoc; waiting: Waiting<void>[] }>();
	private reading = false;
	private writing = false;
	private getsAt = -Infinity;
	private putsAt = -Infinity;
	private getTimer: ReturnType<typeof setTimeout> | null = null;
	private putTimer: ReturnType<typeof setTimeout> | null = null;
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
	}

	close() {
		// Noch Wartendes in eine Transaktion geben; `close` lässt begonnene Transaktionen zu Ende laufen.
		this.flushPuts();
		this.flushGets();
		this.db?.close();
		this.db = null;
	}

	private store(name: "docs" | "meta", mode: IDBTransactionMode) {
		if (!this.db) throw new Error("LocalStore nicht geöffnet");
		return this.db.transaction(name, mode).objectStore(name);
	}

	async get(name: string): Promise<StoredDoc | undefined> {
		// Noch nicht geschriebener Stand ist der aktuelle (sonst läse man an ihm vorbei den alten).
		const waiting = this.puts.get(name);
		if (waiting) return waiting.doc;
		return new Promise((ok, fail) => {
			this.gets.push({ name, ok, fail });
			this.nextGets();
		});
	}

	private nextGets() {
		if (this.reading || this.getTimer !== null || !this.gets.length) return;
		const wait = this.getsAt + GET_EVERY - performance.now();
		if (wait <= 0) return this.flushGets();
		this.getTimer = setTimeout(() => {
			this.getTimer = null;
			if (!this.reading) this.flushGets();
		}, wait);
	}

	private nextPuts() {
		if (this.writing || this.putTimer !== null || !this.puts.size) return;
		const wait = this.putsAt + PUT_EVERY - performance.now();
		if (wait <= 0) return this.flushPuts();
		this.putTimer = setTimeout(() => {
			this.putTimer = null;
			if (!this.writing) this.flushPuts();
		}, wait);
	}

	/** Wartendes jetzt schreiben, nicht erst nach dem Mindestabstand (Beenden, App im Hintergrund). */
	flush() {
		if (this.putTimer !== null) clearTimeout(this.putTimer);
		this.putTimer = null;
		if (!this.writing) this.flushPuts();
	}

	private flushGets() {
		if (!this.gets.length) return;
		const batch = this.gets;
		this.gets = [];
		let os: IDBObjectStore;
		try {
			os = this.store("docs", "readonly");
		} catch (e) {
			for (const g of batch) g.fail(e);
			return;
		}
		this.reading = true;
		this.getsAt = performance.now();
		const done = () => {
			this.reading = false;
			this.nextGets();
		};
		os.transaction.oncomplete = os.transaction.onabort = done;
		for (const g of batch) {
			const r = os.get(g.name);
			r.onsuccess = () => g.ok(r.result as StoredDoc | undefined);
			r.onerror = () => g.fail(r.error);
		}
	}

	/** Namen aller gespeicherten Docs mit diesem Anfang (ohne die Inhalte zu lesen). */
	async names(prefix: string): Promise<string[]> {
		return (await req(this.store("docs", "readonly").getAllKeys(IDBKeyRange.bound(prefix, prefix + "\uffff")))) as string[];
	}

	async put(doc: StoredDoc): Promise<void> {
		return new Promise((ok, fail) => {
			const p = this.puts.get(doc.name);
			// Wartet schon ein älterer Stand desselben Docs, genügt der neue.
			if (p) {
				p.doc = doc;
				p.waiting.push({ ok, fail });
			} else this.puts.set(doc.name, { doc, waiting: [{ ok, fail }] });
			this.nextPuts();
		});
	}

	private flushPuts() {
		if (!this.puts.size) return;
		const batch = [...this.puts.values()];
		this.puts.clear();
		let os: IDBObjectStore;
		try {
			os = this.store("docs", "readwrite");
		} catch (e) {
			for (const p of batch) for (const w of p.waiting) w.fail(e);
			return;
		}
		this.writing = true;
		this.putsAt = performance.now();
		const tx = os.transaction;
		const end = (settle: (w: Waiting<void>) => void) => {
			this.writing = false;
			for (const p of batch) for (const w of p.waiting) settle(w);
			this.nextPuts();
		};
		// Erst mit der Transaktion ist alles gespeichert: Scheitert ein Eintrag, verwirft IndexedDB auch die anderen.
		tx.oncomplete = () => end((w) => w.ok());
		tx.onabort = () => {
			if (batch.length === 1) return end((w) => w.fail(tx.error));
			// Ein Eintrag darf die anderen nicht mitreißen (z. B. Speicher voll): einzeln wiederholen.
			void (async () => {
				for (const p of batch) {
					try {
						await req(this.store("docs", "readwrite").put(p.doc));
						for (const w of p.waiting) w.ok();
					} catch (e) {
						for (const w of p.waiting) w.fail(e);
					}
				}
				end(() => {});
			})();
		};
		for (const p of batch) {
			try {
				os.put(p.doc);
			} catch (e) {
				// Nicht speicherbarer Wert: nur dieser Eintrag scheitert.
				for (const w of p.waiting.splice(0)) w.fail(e);
			}
		}
	}

	async delete(name: string): Promise<void> {
		// Reihenfolge wahren: Wartendes vorher in seine Transaktion geben.
		this.flushPuts();
		await req(this.store("docs", "readwrite").delete(name));
	}

	async getMeta<T>(key: string): Promise<T | undefined> {
		return req(this.store("meta", "readonly").get(key)) as Promise<T | undefined>;
	}

	async setMeta(key: string, value: unknown): Promise<void> {
		await req(this.store("meta", "readwrite").put(value, key));
	}

	/** Mehrere Werte, die nur zusammen gelten: alle oder keiner. */
	async setMetas(values: Record<string, unknown>): Promise<void> {
		const s = this.store("meta", "readwrite");
		await Promise.all(Object.entries(values).map(([k, v]) => req(s.put(v, k))));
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
		this.flushPuts();
		await req(this.store("docs", "readwrite").clear());
		await req(this.store("meta", "readwrite").clear());
	}
}
