/**
 * Verwaltet Y.Docs eines Space: lädt sie lokal (IndexedDB), koppelt sie an den Server,
 * zählt Referenzen und entlädt sie wieder. Nur offene Notizen + Index bleiben dauerhaft im RAM.
 */
import * as Y from "yjs";
import type { Connection } from "../net/Connection";
import { docName, INDEX_DOC } from "../net/protocol";
import { DocSession, REMOTE } from "./DocSession";
import type { LocalStore } from "./LocalStore";
import type { SpaceKey } from "../crypto/e2ee";
import { trackAuthorship, type Author, type TrackOptions } from "../blame/authorship";

interface Live {
	session: DocSession;
	refs: number;
	base?: string;
	edited?: number;
	persistTimer: number | null;
	releaseTimer: number | null;
	loaded: Promise<void>;
	/** Stand aus IndexedDB wird gerade eingespielt (ist schon gespeichert). */
	loading: boolean;
	/** Laufende `withDoc`-Abgleiche vor ihrem Arbeitsschritt: Sie übernehmen fremde Änderungen ohnehin. */
	quiet: number;
	/** Laufende `withDoc`-Aufrufe: Erst danach speichern, dann stehen Stand und Grundlage in einem Schreibvorgang. */
	busy: number;
	/** Laufender Schreibvorgang. */
	saving: Promise<void> | null;
	/** Seit dem letzten Speichern hat sich etwas geändert (Doc, Grundlage oder Log-Position). */
	unsaved: boolean;
	/** Dauer des letzten Kodierens beim Speichern (ms) – große Docs seltener speichern. */
	encodeMs: number;
}

const PERSIST_DELAY = 400;
/** Speichern darf höchstens etwa 1/PERSIST_COST_FACTOR der Zeit kosten (große Docs, Index mit Tausenden Einträgen). */
const PERSIST_COST_FACTOR = 25;
const PERSIST_MAX_DELAY = 4000;
const RELEASE_DELAY = 3000;
/** Bei so vielen geladenen Docs (Massenabgleich) früher freigeben: Arbeitsspeicher, vor allem auf Handys. */
const RELEASE_BUSY = 100;
const RELEASE_BUSY_DELAY = 300;
/** Offline geänderte Docs gleichzeitig nachreichen (warten fast nur auf das Netz). */
const FLUSH_PARALLEL = 16;
/**
 * So viele neue Docs dürfen ohne Antwort des Servers unterwegs sein. Jedes erzeugt bis zu 3 Frames, sein Sendekanal fasst
 * 2048; ist er voll, trennt er die Verbindung.
 */
const SEED_OPEN = 128;

export class DocManager {
	private live = new Map<string, Live>();
	/** Wird bei jedem Remote-Update eines geladenen Docs aufgerufen (z. B. um die Datei zu schreiben). */
	onRemoteUpdate: ((docId: string) => void) | null = null;
	private dirty = new Set<string>();
	private dirtyLoaded: Promise<void>;
	private destroyed = false;
	private flushing: Promise<void> | null = null;
	private dirtyTimer: number | null = null;
	private dirtyTries = 0;
	/** Neue Docs aus `seed`, auf deren Abo der Server noch nicht geantwortet hat. */
	private seeding = 0;
	/** Dauer bis zur Antwort auf ein Abo in `withDoc` (`ok` false: keine) – steuert die Parallelität. */
	onAnswer: ((ms: number, ok: boolean) => void) | null = null;
	/** Nur-Lese-Zugriff: Der Server fragt nicht nach unserem Stand und nimmt nichts an. */
	readOnly: () => boolean = () => false;

	/** Gesetzt: lokale Änderungen mit Person und Zeit versehen (Blame, siehe blame/authorship.ts). */
	authorship: (TrackOptions & { who: () => Author | null }) | null = null;

	/** Entschlüsseln schlug fehl (einmal pro Ursache melden). */
	onDecryptError: ((docId: string, e: Error) => void) | null = null;

	constructor(
		readonly conn: Connection,
		readonly store: LocalStore,
		readonly space: string,
		/** Gesetzt = Ende-zu-Ende-verschlüsselter Space. */
		readonly key: SpaceKey | null = null,
	) {
		this.dirtyLoaded = store.getMeta<string[]>(`dirty:${space}`).then((d) => {
			for (const id of d ?? []) this.dirty.add(id);
		});
		conn.onStatus((s) => {
			if (s === "online") void this.flushDirty();
		});
	}

	/** Doc holen (Referenz +1). `awareness` nur für Live-Ansichten. */
	async acquire(docId: string, opts: { awareness?: boolean; quiet?: boolean; fill?: (doc: Y.Doc) => string | undefined } = {}): Promise<DocSession> {
		let l = this.live.get(docId);
		if (l && opts.awareness && !l.session.awareness) {
			// Upgrade auf Live-Ansicht: Session mit Awareness neu aufbauen (selbes Y.Doc).
			const old = l.session;
			old.destroy(); // vor dem Neuanlegen: beide Sessions teilen sich den Handler-Platz der Verbindung
			l.session = this.newSession(docId, old.doc, { awareness: true });
			l.session.adopt(old);
			// Noch nicht gestartet (lokaler Stand lädt noch)? Dann startet sie der Lade-Abschluss.
			if (old.isStarted) l.session.start();
			this.hookDirty(docId, l.session);
		}
		if (!l) {
			// Eigene guid: Yjs würfelt sonst je Doc eine UUID Ziffer für Ziffer (messbar bei Tausenden Docs), benutzt wird sie nicht.
			const doc = new Y.Doc({ guid: docId });
			const session = this.newSession(docId, doc, opts);
			const entry: Live = { session, refs: 0, persistTimer: null, releaseTimer: null, loaded: Promise.resolve(), loading: false, quiet: 0, busy: 0, saving: null, unsaved: false, encodeMs: 0 };
			entry.loaded = this.store.get(docName(this.space, docId)).then((rec) => {
				if (rec?.state?.length) {
					entry.loading = true;
					try {
						Y.applyUpdate(doc, rec.state, REMOTE);
					} finally {
						entry.loading = false;
					}
				}
				entry.base = rec?.base;
				entry.edited = rec?.edited;
				if (opts.fill && !rec) {
					entry.base = opts.fill(doc);
					this.schedulePersist(docId);
				}
				// Erst jetzt abonnieren: mit dem geladenen Stand (siehe DocSession), verschlüsselt ab der gespeicherten Log-Position.
				entry.session.start(rec?.e2ee);
			});
			// Lesefehler: nicht behalten, sonst schlüge jeder weitere Zugriff bis zum Neustart fehl.
			entry.loaded = entry.loaded.catch((e) => {
				if (this.live.get(docId) === entry) this.live.delete(docId);
				if (entry.persistTimer !== null) window.clearTimeout(entry.persistTimer);
				if (entry.releaseTimer !== null) window.clearTimeout(entry.releaseTimer);
				entry.session.destroy();
				doc.destroy();
				throw e;
			});
			const a = this.authorship;
			if (a && docId !== INDEX_DOC) trackAuthorship(doc, a.who, { ...a, ignore: [REMOTE, ...(a.ignore ?? [])] });
			doc.on("update", (_u: Uint8Array, origin: unknown) => {
				if (entry.loading) {
					// Gespeicherter Stand: nichts neu zu speichern. Die Datei abgleichen lassen, außer ein Abgleich lädt gerade.
					if (entry.quiet === 0) this.onRemoteUpdate?.(docId);
					return;
				}
				if (origin === REMOTE) {
					if (entry.quiet === 0) this.onRemoteUpdate?.(docId);
				} else entry.edited = Date.now();
				this.schedulePersist(docId);
			});
			this.hookDirty(docId, session);
			this.live.set(docId, (l = entry));
		}
		l.refs++;
		if (opts.quiet) l.quiet++;
		if (l.releaseTimer !== null) window.clearTimeout(l.releaseTimer);
		l.releaseTimer = null;
		await l.loaded;
		return l.session;
	}

	private newSession(docId: string, doc: Y.Doc, opts: { awareness?: boolean }) {
		const s = new DocSession(this.conn, docName(this.space, docId), doc, { ...opts, key: this.key, deferStart: true });
		s.onDurable = () => this.schedulePersist(docId);
		s.onRejected = () => {
			// Kam bei bestehender Verbindung etwas nicht an, bleibt es vorgemerkt und wird erneut hochgeladen.
			if (this.readOnly()) return;
			this.markDirty(docId);
			this.retryDirty();
		};
		s.onUnsent = () => this.markDirty(docId);
		s.onDecryptError = (e) => this.onDecryptError?.(docId, e);
		return s;
	}

	private hookDirty(docId: string, s: DocSession) {
		// Updates, die nicht gesendet werden konnten, beim nächsten Online-Gehen nachreichen.
		s.doc.on("update", (_u: Uint8Array, origin: unknown) => {
			if (origin !== REMOTE && this.conn.status !== "online") this.markDirty(docId);
		});
	}

	release(docId: string, immediate = false) {
		const l = this.live.get(docId);
		if (!l) return;
		l.refs = Math.max(0, l.refs - 1);
		if (l.refs > 0) return;
		if (immediate) void this.drop(docId, l, true);
		else l.releaseTimer = window.setTimeout(() => void this.drop(docId, l), this.live.size > RELEASE_BUSY ? RELEASE_BUSY_DELAY : RELEASE_DELAY);
	}

	/**
	 * Speichern und entladen. Bis der Stand gespeichert ist, bleibt das Doc in `live`: Wer es in der Zwischenzeit braucht,
	 * bekommt dieses Doc statt eines neu geladenen, veralteten – und nie zwei Sessions desselben Docs nebeneinander.
	 */
	private async drop(docId: string, l: Live, immediate = false) {
		l.releaseTimer = null;
		const later = () => (l.releaseTimer = window.setTimeout(() => void this.drop(docId, l), RELEASE_BUSY_DELAY));
		// Die Antwort des Servers ist noch unterwegs (schmale Leitung): Entladen hieße, sie zu verwerfen.
		if (!immediate && l.refs === 0 && this.live.get(docId) === l && l.session.awaiting) return void later();
		const inUse = () => l.refs > 0 || l.releaseTimer !== null || this.live.get(docId) !== l;
		for (let i = 0; !inUse() && l.unsaved && i < 3; i++) await this.persistNow(docId, l).catch((e) => console.warn("[tandem] Speichern", docId, e));
		if (inUse()) return;
		// Nicht speicherbar (z. B. Speicher voll): im Arbeitsspeicher behalten und weiter versuchen, statt es zu verlieren.
		if (l.unsaved && !this.destroyed) return void (l.releaseTimer = window.setTimeout(() => void this.drop(docId, l), RELEASE_DELAY));
		this.live.delete(docId);
		if (l.persistTimer !== null) window.clearTimeout(l.persistTimer);
		// Verschlüsselt: noch unbestätigte Updates → beim nächsten Online-Gehen erneut laden und senden.
		if (l.session.e2eeState()?.pending) this.markDirty(docId);
		l.session.destroy();
		l.session.doc.destroy();
	}

	/**
	 * Kurzzeitig laden, synchronisieren (falls online) und `fn` ausführen.
	 * `reconciles`: `fn` gleicht selbst Datei und Doc ab. Bis `fn` startet, lösen fremde Änderungen (und der lokale
	 * Stand beim Laden) dann keinen weiteren Abgleich über `onRemoteUpdate` aus – `fn` sieht sie ohnehin. Sonst
	 * stieße jeder Abgleich gleich den nächsten an.
	 */
	async withDoc<T>(
		docId: string,
		fn: (s: DocSession, l: { readonly base?: string; setBase(b: string): void }) => T | Promise<T>,
		syncTimeout = 4000,
		opts: { reconciles?: boolean; giveUp?: () => boolean } = {},
	): Promise<T> {
		const quiet = !!opts.reconciles;
		let s: DocSession;
		try {
			s = await this.acquire(docId, { quiet });
		} catch (e) {
			const l = this.live.get(docId);
			if (l && quiet) l.quiet--;
			throw e;
		}
		const l = this.live.get(docId)!;
		l.busy++;
		try {
			try {
				if (this.conn.status === "online" && !s.synced) {
					const t0 = Date.now();
					const ok = await s.whenSynced(syncTimeout, opts.giveUp);
					if (this.conn.status === "online" && (ok || !opts.giveUp?.())) this.onAnswer?.(Date.now() - t0, ok);
				}
			} finally {
				if (quiet) l.quiet--;
			}
			return await fn(s, {
				// Immer der aktuelle Wert: Während `fn` wartet, kann das Speichern im Editor die Grundlage nachziehen.
				get base() {
					return l.base;
				},
				setBase: (b) => {
					this.setBase(docId, b);
				},
			});
		} finally {
			l.busy--;
			this.release(docId);
		}
	}

	/**
	 * Neues Doc mit eben gewürfelter Kennung, die noch niemand kennt: `fill` füllt es (und liefert die Grundlage), bevor es
	 * abonniert wird. So ist der Inhalt ohne Umlauf beim Server, vor dem Index-Eintrag. Nur für unverschlüsselte Spaces.
	 * Bestätigt ist damit nichts, danach gehört ein normaler Abgleich.
	 */
	async seed(docId: string, fill: (doc: Y.Doc) => string | undefined): Promise<void> {
		try {
			const s = await this.acquire(docId, { fill });
			this.seeding++;
			const answered = s.whenSynced().finally(() => this.seeding--);
			if (this.seeding > SEED_OPEN) await answered;
		} finally {
			this.release(docId);
		}
	}

	getBase(docId: string): string | undefined {
		return this.live.get(docId)?.base;
	}
	setBase(docId: string, base: string) {
		const l = this.live.get(docId);
		if (!l || l.base === base) return;
		l.base = base;
		this.schedulePersist(docId);
	}

	isLive(docId: string) {
		return this.live.has(docId);
	}

	/** Bei bestehender Verbindung erneut hochladen, mit wachsendem Abstand. */
	private retryDirty() {
		if (this.dirtyTimer !== null || this.destroyed) return;
		this.dirtyTimer = window.setTimeout(() => {
			this.dirtyTimer = null;
			if (this.conn.status === "online") void this.flushDirty();
		}, Math.min(300_000, 5000 * 2 ** this.dirtyTries++));
	}

	private markDirty(docId: string) {
		if (this.dirty.has(docId) || this.destroyed) return;
		this.dirty.add(docId);
		void this.store.setMeta(`dirty:${this.space}`, [...this.dirty]);
	}

	/** Offline entstandene Änderungen hochladen: Abgleich per Step1/Step2 genügt. */
	flushDirty(): Promise<void> {
		return (this.flushing ??= this.doFlushDirty().finally(() => (this.flushing = null)));
	}

	private async doFlushDirty() {
		await this.dirtyLoaded;
		// Nur-Lese-Zugriff: vorgemerkt lassen, falls das Schreibrecht zurückkommt.
		if (this.destroyed || this.readOnly()) return;
		const ids = [...this.dirty];
		if (!ids.length) return;
		let next = 0;
		const worker = async () => {
			while (next < ids.length && !this.destroyed && this.conn.status === "online") {
				const id = ids[next++];
				try {
					if (await this.withDoc(id, (s) => this.delivered(s), 8000)) this.dirty.delete(id);
				} catch (e) {
					console.warn("[tandem] Hochladen", id, e);
				}
			}
		};
		await Promise.all(Array.from({ length: Math.min(FLUSH_PARALLEL, ids.length) }, worker));
		if (this.dirty.size === 0) this.dirtyTries = 0;
		else if (this.conn.status === "online") this.retryDirty();
		if (!this.destroyed) await this.store.setMeta(`dirty:${this.space}`, [...this.dirty]);
	}

	/**
	 * Hat der Server alles aus diesem Doc? Er nennt beim Abo, was er hat, und bekommt genau den Rest. `true` erst, nachdem
	 * er das verarbeitet hat.
	 */
	private async delivered(s: DocSession): Promise<boolean> {
		// Vorher abgelehnt: neu abonnieren, dann fragt der Server erneut nach allem, was ihm fehlt.
		if (s.lastError) {
			await s.resubscribe();
		}
		// Eine Ablehnung des Hochgeladenen kommt vor dem Pong: erst danach ist es wirklich angekommen.
		return s.synced && (await s.whenAnswered()) && (await this.conn.roundtrip()) && s.synced && !s.lastError;
	}

	/**
	 * Lokalen Stand mit dem Server vergleichen: Das Abo nennt, was hier bekannt ist, zurück kommt nur, was fehlt, und
	 * umgekehrt. `ok`: beide haben alles (Nur-Lese-Geräte: hier ist alles da); `stale`: `same` verneint, dass Doc und
	 * Grundlage übereinstimmen – die Datei ist abzugleichen (das löst dieser Vergleich nicht selbst aus).
	 */
	compare(docId: string, same: (doc: Y.Doc, base: string | undefined) => boolean): Promise<{ ok: boolean; stale: boolean }> {
		return this.withDoc(
			docId,
			async (s, l) => {
				const ok = this.readOnly() ? s.synced && !s.lastError : await this.delivered(s);
				return { ok, stale: !same(s.doc, l.base) };
			},
			8000,
			{ reconciles: true },
		);
	}

	private schedulePersist(docId: string) {
		if (this.destroyed) return;
		const l = this.live.get(docId);
		if (!l) return;
		l.unsaved = true;
		if (l.persistTimer !== null) return;
		// Der Index bleibt immer geladen und wird nur per Zeitgeber gesichert: kurz halten, sonst kann ein
		// Absturz offline gelöschte/umbenannte Dateien zurückbringen bzw. doppeln.
		const delay =
			docId === INDEX_DOC ? PERSIST_DELAY : Math.min(PERSIST_MAX_DELAY, Math.max(PERSIST_DELAY, l.encodeMs * PERSIST_COST_FACTOR));
		const save = () => {
			if (l.busy) l.persistTimer = window.setTimeout(save, PERSIST_DELAY);
			else
				void this.persistNow(docId, l).catch((e) => {
					console.warn("[tandem] Speichern", docId, e);
					// Erneut versuchen, auch ohne weitere Änderung (der Index wird nur hierüber gesichert).
					if (this.live.get(docId) === l && l.persistTimer === null) l.persistTimer = window.setTimeout(save, PERSIST_MAX_DELAY);
				});
		};
		l.persistTimer = window.setTimeout(save, delay);
	}

	private async persistNow(docId: string, l: Live) {
		if (l.persistTimer !== null) window.clearTimeout(l.persistTimer);
		l.persistTimer = null;
		await l.loaded;
		if (this.destroyed) return;
		// Nichts Neues: Fertig ist es trotzdem erst, wenn der laufende Schreibvorgang durch ist.
		if (!l.unsaved) return void (await l.saving);
		l.unsaved = false;
		const t0 = performance.now();
		const state = Y.encodeStateAsUpdate(l.session.doc);
		l.encodeMs = performance.now() - t0;
		const saving = this.store.put({
			name: docName(this.space, docId),
			state,
			base: l.base,
			edited: l.edited,
			e2ee: l.session.e2eeState(),
		});
		l.saving = saving;
		try {
			await saving;
		} catch (e) {
			l.unsaved = true;
			throw e;
		} finally {
			if (l.saving === saving) l.saving = null;
		}
	}

	/** Alles Ungespeicherte sofort speichern und Laufendes abwarten. Wirft, wenn etwas nicht gespeichert werden konnte. */
	async flushAllPersists() {
		const saving = Promise.allSettled(
			[...this.live]
				.filter(([, l]) => l.unsaved || l.saving)
				.map(async ([id, l]) => {
					try {
						await this.persistNow(id, l);
					} catch (e) {
						this.schedulePersist(id);
						throw e;
					}
				}),
		);
		// Bis dahin haben alle ihren Stand übergeben (alle Docs sind geladen).
		window.setTimeout(() => this.store.flush?.(), 0);
		const results = await saving;
		const bad = results.find((r) => r.status === "rejected");
		if (bad) throw (bad as PromiseRejectedResult).reason;
	}

	/** Ausstehendes Speichern sofort erledigen (falls das Doc gerade geladen ist). */
	async flushPersist(docId: string) {
		const l = this.live.get(docId);
		if (l) await this.persistNow(docId, l);
	}

	async forget(docId: string) {
		await this.store.delete(docName(this.space, docId));
	}

	async destroy() {
		if (this.dirtyTimer !== null) window.clearTimeout(this.dirtyTimer);
		for (const l of this.live.values()) if (l.releaseTimer !== null) window.clearTimeout(l.releaseTimer);
		// Gemeinsam in einer Transaktion: Beim Beenden bleibt womöglich nicht viel Zeit.
		await this.flushAllPersists().catch(() => {});
		for (const [id, l] of [...this.live]) {
			await this.persistNow(id, l).catch(() => {});
			l.session.destroy();
			l.session.doc.destroy();
		}
		this.destroyed = true;
		this.live.clear();
		this.onRemoteUpdate = null;
	}
}
