/**
 * Ein Y.Doc, das über die gemeinsame Verbindung mit dem Server synchronisiert wird.
 * - Abo = SYNC Step1 mit eigenem State-Vector; nach jedem (Wieder-)Verbinden erneut. Der DocManager startet es erst,
 *   wenn der lokale Stand geladen ist (`deferStart`). Sonst beantwortet ein schneller Server das Abo, bevor offline
 *   entstandene Änderungen im Doc sind: Sie gälten als abgeglichen und kämen nie beim Server an.
 * - Lokale Updates gehen sofort raus (kein Sammeln → Live-Gefühl).
 * - Optional mit Awareness (nur offene Notizen / Index für Präsenz).
 *
 * Verschlüsselte Spaces (`key` gesetzt, docs/E2EE.md): Der Server kann keine State-Vectors auswerten,
 * er führt nur ein Log aus Chiffretext. Abo = ESUB ab der zuletzt gelesenen Zeile (`cursor`), lokale
 * Updates warten in `pending`, bis der Server sie per EACK bestätigt – auch über Neustarts hinweg
 * (DocManager speichert `cursor` und `pending` mit dem Doc).
 */
import * as Y from "yjs";
import { Awareness, applyAwarenessUpdate, encodeAwarenessUpdate, removeAwarenessStates } from "y-protocols/awareness";
import type { Connection, DocHandler } from "../net/Connection";
import { Msg, SyncSub } from "../net/protocol";
import type { SpaceKey } from "../crypto/e2ee";

export const REMOTE = Symbol("tandem-remote");

/** Ab so vielen Log-Zeilen verdichtet der Client ein verschlüsseltes Doc. */
export const E2EE_COMPACT_ROWS = 64;

/** Höchstens so lange auf eine Antwort warten, auch wenn auf der Verbindung noch Daten fließen. */
const SYNC_MAX_WAIT = 60_000;

/** Größere Updates einzeln senden: Zusammenfassen kostete mehr als ein Frame. */
const BATCH_MAX = 65_536;

/** Doc ohne jeden Inhalt und ohne Vorgeschichte: Es ist nicht „leer“, sein Stand ist hier unbekannt. */
export function isBlank(doc: Y.Doc): boolean {
	return doc.store.clients.size === 0;
}

export interface E2eeState {
	cursor: number;
	pending?: Uint8Array;
}

export class DocSession {
	readonly awareness: Awareness | null;
	private _synced = false;
	private syncWaiters: ((ok: boolean) => void)[] = [];
	private subscribedAt = 0;
	/** Größe und Dauer der letzten Antwort auf ein Abo. */
	answer: { bytes: number; ms: number } | null = null;
	/** Verschlüsselt: Ein Paket wurde abgelehnt; welches, sagt der Server nicht. Bestätigungen gelten erst nach dem nächsten Abo wieder. */
	private ackLost = false;
	/** Der Server hat etwas abgelehnt (vorübergehend oder nicht): Lokales ist womöglich nicht angekommen. */
	onRejected: (() => void) | null = null;
	/** Ein lokales Update ging nicht raus (Verbindung eben getrennt). */
	onUnsent: (() => void) | null = null;
	private offStatus: () => void;
	private handler: DocHandler;
	/** Server hat nach unserem Stand gefragt und ihn bekommen (Step1 → Step2): Offline Entstandenes ist unterwegs. */
	answered = false;
	private destroyed = false;
	readOnly = false;
	lastError: string | null = null;
	/** Verschlüsselt: letzte vom Server gelesene Log-Zeile. */
	cursor = 0;
	/** Verschlüsselt: lokale Updates, die der Server noch nicht bestätigt hat (n = laufende Nummer). */
	private pending: { n: number; u: Uint8Array }[] = [];
	private nextN = 1;
	/** Pro gesendetem Paket die höchste enthaltene Nummer – EACKs kommen in derselben Reihenfolge. */
	private inflight: number[] = [];
	/** Ein- und ausgehende Krypto-Arbeit strikt nacheinander (Reihenfolge der Updates bleibt erhalten). */
	private inChain: Promise<void> = Promise.resolve();
	private outChain: Promise<void> = Promise.resolve();
	private started: boolean;
	/** Verschlüsselt: `cursor`/`pending` haben sich geändert → speichern lassen. */
	onDurable: (() => void) | null = null;
	/** Verschlüsselt: Entschlüsseln schlug fehl (falsche Passphrase / veränderte Daten). */
	onDecryptError: ((e: Error) => void) | null = null;

	constructor(
		readonly conn: Connection,
		readonly name: string,
		readonly doc: Y.Doc,
		opts: { awareness?: boolean; key?: SpaceKey | null; deferStart?: boolean } = {},
	) {
		this.key = opts.key ?? null;
		this.awareness = opts.awareness ? new Awareness(doc) : null;
		this.handler = {
			onSync: (sub, data) => this.onSync(sub, data),
			onAwareness: (data) => {
				if (!this.awareness) return;
				if (!this.key) return applyAwarenessUpdate(this.awareness, data, REMOTE);
				const key = this.key;
				this.inChain = this.inChain.then(async () => {
					if (this.destroyed || !this.awareness) return;
					applyAwarenessUpdate(this.awareness, await key.openAwareness(this.name, data), REMOTE);
				}).catch((e) => console.warn("[tandem] Awareness", e));
			},
			onError: (code, message) => {
				this.lastError = `${code} ${message}`;
				// Unbestätigtes bleibt erhalten: Die Ablehnung kann vorübergehend sein (auch ein 403, etwa beim Trennen).
				if (code === 403) this.readOnly = true;
				this.inflight = [];
				this.ackLost = true;
				console.warn(`[tandem] ${name}: ${code} ${message}`);
				this.onRejected?.();
				if (!this._synced) this.wake(false);
			},
			onELog: (total, rows) => this.onELog(total, rows),
			onEUpd: (id, data) => this.onEUpd(id, data),
			onEAck: (id) => this.onEAck(id),
		};
		conn.register(name, this.handler);
		doc.on("update", this.onLocalUpdate);
		this.awareness?.on("update", this.onAwarenessChange);
		this.offStatus = conn.onStatus((s) => {
			if (s === "online") this.subscribe();
			else {
				this._synced = this.answered = false;
				this.inflight = [];
			}
		});
		this.started = !opts.deferStart;
		if (this.started && conn.status === "online") this.subscribe();
	}

	readonly key: SpaceKey | null;

	get isStarted() {
		return this.started;
	}

	/** Neue Session für dasselbe Doc (Upgrade auf Awareness): Log-Position und offene Updates übernehmen. */
	adopt(old: DocSession) {
		this.cursor = old.cursor;
		this.pending = [...old.pending];
		this.nextN = old.nextN;
	}

	/** Verzögerten Start nachholen (DocManager: erst nachdem der lokale Stand geladen ist). */
	start(state?: E2eeState) {
		if (this.started) return;
		if (state) {
			this.cursor = state.cursor;
			if (state.pending?.length) this.pending.unshift({ n: 0, u: state.pending });
		}
		this.started = true;
		if (this.conn.status === "online") this.subscribe();
	}

	/** Für den DocManager: was dauerhaft gespeichert werden muss. */
	e2eeState(): E2eeState | undefined {
		if (!this.key) return undefined;
		return { cursor: this.cursor, pending: this.pending.length ? Y.mergeUpdates(this.pending.map((p) => p.u)) : undefined };
	}

	get synced() {
		return this._synced;
	}

	/** Wartet auf den ersten vollständigen Abgleich – oder gibt auf, wenn `timeout` ms lang nichts mehr vom Server kommt. */
	whenSynced(timeout = 5000, giveUp?: () => boolean): Promise<boolean> {
		if (this._synced) return Promise.resolve(true);
		return new Promise((ok) => {
			const start = Date.now();
			let t: number;
			const waiter = (r: boolean) => {
				window.clearTimeout(t);
				ok(r);
			};
			// Solange Daten fließen, steht unsere Antwort nur an (schmale Leitung, viele Docs): weiter warten.
			const check = () => {
				const now = Date.now();
				const left = Math.min(Math.max(start, this.conn.lastReceived ?? 0) + timeout, start + SYNC_MAX_WAIT) - now;
				if (left > 0 && this.conn.status === "online" && !this.destroyed && !giveUp?.()) {
					t = window.setTimeout(check, giveUp ? Math.min(left, 250) : left);
					return;
				}
				this.syncWaiters = this.syncWaiters.filter((w) => w !== waiter);
				ok(false);
			};
			t = window.setTimeout(check, timeout);
			this.syncWaiters.push(waiter);
		});
	}

	private wake(ok: boolean) {
		for (const w of this.syncWaiters.splice(0)) w(ok);
	}

	/** Abo gestellt, Antwort steht noch aus. */
	get awaiting() {
		return this.started && !this._synced && !this.lastError && this.conn.status === "online" && Date.now() - this.subscribedAt < SYNC_MAX_WAIT;
	}

	/**
	 * Wartet, bis der Server unseren Stand abgefragt und bekommen hat bzw. (verschlüsselt) alle Updates bestätigt sind.
	 * false: Verbindung abgebrochen oder keine Antwort. Nur-Lese-Mitglieder fragt der Server nicht.
	 */
	async whenAnswered(timeout = 8000): Promise<boolean> {
		const done = () => this.readOnly || (this.key ? this.pending.length === 0 : this.answered);
		for (const end = Date.now() + timeout; !done(); ) {
			if (this.destroyed || !this._synced || Date.now() > end) return false;
			await new Promise((ok) => window.setTimeout(ok, 5));
		}
		return true;
	}

	/**
	 * Nach einer Ablehnung bei bestehender Verbindung: Abgleich von vorn. Erst müssen alle Antworten auf früher Gesendetes
	 * da und verarbeitet sein, sonst gälte eine alte Bestätigung oder Ablehnung für ein neues Paket.
	 */
	resubscribe(): Promise<void> {
		// Je Doc nur einer: Ein zweites Abo dazwischen setzte Zustand und Fehler zurück, auf die das erste noch wartet.
		return (this.resubscribing ??= this.doResubscribe().finally(() => (this.resubscribing = null)));
	}
	private resubscribing: Promise<void> | null = null;

	private async doResubscribe() {
		if (this.conn.status !== "online" || this.destroyed) return;
		this.flushBatch();
		// Bis dahin nichts Neues senden (verschlüsselt); es bleibt in `pending`.
		this._synced = false;
		if (!(await this.conn.roundtrip())) return;
		await this.inChain;
		this.subscribe();
		await this.whenSynced(8000);
	}

	private subscribe() {
		if (!this.started || this.destroyed) return;
		this.flushBatch();
		this._synced = this.answered = this.readOnly = this.ackLost = false;
		this.lastError = null;
		this.subscribedAt = Date.now();
		if (this.key) {
			this.inflight = [];
			this.conn.send({ type: Msg.ESub, doc: this.name, since: this.cursor });
		} else {
			this.conn.send({ type: Msg.Sync, doc: this.name, sub: SyncSub.Step1, data: Y.encodeStateVector(this.doc) });
		}
		if (this.awareness && this.awareness.getLocalState() !== null) this.sendAwareness([this.doc.clientID]);
	}

	private sendAwareness(clients: number[]) {
		if (!this.awareness) return;
		const data = encodeAwarenessUpdate(this.awareness, clients);
		if (!this.key) {
			this.conn.send({ type: Msg.Awareness, doc: this.name, data });
			return;
		}
		const key = this.key;
		this.outChain = this.outChain
			.then(async () => {
				const sealed = await key.sealAwareness(this.name, data);
				if (!this.destroyed) this.conn.send({ type: Msg.Awareness, doc: this.name, data: sealed });
			})
			.catch((e) => console.warn("[tandem] Awareness senden", e));
	}

	// ── Verschlüsselte Spaces ──────────────────────────────────────────

	private markSynced() {
		if (this._synced) return;
		this._synced = true;
		this.wake(true);
	}

	private onELog(total: number, rows: { id: number; data: Uint8Array }[]) {
		const key = this.key;
		if (!key) return;
		this.inChain = this.inChain
			.then(async () => {
				if (this.destroyed) return;
				// Erst alles entschlüsseln, dann in einem Rutsch anwenden (ein Remote-Update statt vieler).
				const plain: Uint8Array[] = [];
				let last = this.cursor;
				for (const r of rows) {
					if (r.id <= this.cursor) continue;
					plain.push(await key.openDoc(this.name, r.data));
					last = r.id;
				}
				if (this.destroyed) return;
				if (plain.length) Y.applyUpdate(this.doc, plain.length === 1 ? plain[0] : Y.mergeUpdates(plain), REMOTE);
				if (last !== this.cursor) {
					this.cursor = last;
					this.onDurable?.();
				}
				this.flushPending();
				this.markSynced();
				if (total >= E2EE_COMPACT_ROWS && !this.readOnly && this.cursor > 0) await this.compact(key);
			})
			.catch((e) => this.decryptFailed(e));
	}

	private onEUpd(id: number, data: Uint8Array) {
		const key = this.key;
		if (!key) return;
		this.inChain = this.inChain
			.then(async () => {
				if (this.destroyed || id <= this.cursor) return;
				const u = await key.openDoc(this.name, data);
				if (this.destroyed) return;
				Y.applyUpdate(this.doc, u, REMOTE);
				this.cursor = id;
				this.onDurable?.();
			})
			.catch((e) => this.decryptFailed(e));
	}

	private onEAck(id: number) {
		// In die Eingangskette, damit `cursor` nie an noch nicht angewendeten fremden Updates vorbeizieht.
		this.inChain = this.inChain.then(() => {
			const upto = this.ackLost ? undefined : this.inflight.shift();
			if (upto !== undefined) this.pending = this.pending.filter((p) => p.n > upto);
			if (id > this.cursor) this.cursor = id;
			this.onDurable?.();
		});
	}

	private decryptFailed(e: unknown) {
		const err = e instanceof Error ? e : new Error(String(e));
		this.lastError = err.message;
		console.error(`[tandem] ${this.name}:`, err);
		this.onDecryptError?.(err);
	}

	/** Alle noch unbestätigten lokalen Updates als ein Paket senden. */
	private flushPending() {
		this.batch = [];
		if (!this.pending.length || this.readOnly) return;
		const upto = this.pending[this.pending.length - 1].n;
		const merged = this.pending.length === 1 ? this.pending[0].u : Y.mergeUpdates(this.pending.map((p) => p.u));
		this.sendSealed(merged, upto);
	}

	private sendSealed(update: Uint8Array, upto: number) {
		const key = this.key!;
		this.outChain = this.outChain
			.then(async () => {
				const data = await key.sealDoc(this.name, update);
				if (this.destroyed || !this._synced) return;
				if (this.conn.send({ type: Msg.EUpd, doc: this.name, id: 0, data }) && !this.ackLost) this.inflight.push(upto);
			})
			.catch((e) => console.warn("[tandem] Verschlüsseln", e));
	}

	private async compact(key: SpaceKey) {
		const state = await key.sealDoc(this.name, Y.encodeStateAsUpdate(this.doc));
		if (!this.destroyed) this.conn.send({ type: Msg.ECompact, doc: this.name, upto: this.cursor, data: state });
	}

	private onSync(sub: number, data: Uint8Array) {
		if (this.destroyed) return;
		if (sub === SyncSub.Step1) {
			this.answered = this.conn.send({ type: Msg.Sync, doc: this.name, sub: SyncSub.Step2, data: Y.encodeStateAsUpdate(this.doc, data) });
			return;
		}
		const at = Date.now();
		Y.applyUpdate(this.doc, data, REMOTE);
		if (sub === SyncSub.Step2 && !this._synced) {
			this.answer = { bytes: data.length, ms: at - this.subscribedAt };
			this._synced = true;
			this.wake(true);
		}
	}

	private onLocalUpdate = (update: Uint8Array, origin: unknown) => {
		if (origin === REMOTE || this.destroyed) return;
		if (!this.key) {
			this.queue(update);
			return;
		}
		const n = this.nextN++;
		this.pending.push({ n, u: update });
		this.onDurable?.();
		// Vor dem ersten ELOG nicht senden: dann geht alles gesammelt in flushPending() raus.
		if (this._synced && !this.readOnly) this.queue(update, n);
	};

	/**
	 * Was im selben Moment entsteht (Text und Autorenvermerk), geht als ein Paket raus – noch vor dem nächsten Ereignis, also
	 * ohne spürbare Verzögerung.
	 */
	private batch: Uint8Array[] = [];
	/** Verschlüsselt: höchste Nummer in `batch`; nur bis dahin gilt die Bestätigung des Pakets. */
	private batchUpto = 0;

	private queue(update: Uint8Array, n = 0) {
		if (update.length > BATCH_MAX) this.flushBatch();
		this.batch.push(update);
		this.batchUpto = n;
		if (update.length > BATCH_MAX) this.flushBatch();
		else if (this.batch.length === 1) queueMicrotask(() => this.flushBatch());
	}

	private flushBatch() {
		if (!this.batch.length || this.destroyed) return;
		const data = this.batch.length === 1 ? this.batch[0] : Y.mergeUpdates(this.batch);
		this.batch = [];
		if (this.key) {
			// Inzwischen getrennt oder abgelehnt: bleibt in `pending`.
			if (this._synced && !this.readOnly) this.sendSealed(data, this.batchUpto);
		} else if (!this.conn.send({ type: Msg.Sync, doc: this.name, sub: SyncSub.Update, data })) this.onUnsent?.();
	}

	private onAwarenessChange = (
		{ added, updated, removed }: { added: number[]; updated: number[]; removed: number[] },
		origin: unknown,
	) => {
		if (origin === REMOTE || !this.awareness) return;
		this.sendAwareness([...added, ...updated, ...removed]);
	};

	destroy() {
		if (this.destroyed) return;
		if (this.awareness) {
			removeAwarenessStates(this.awareness, [this.doc.clientID], "local");
			this.awareness.off("update", this.onAwarenessChange);
			this.awareness.destroy();
		}
		this.flushBatch();
		this.destroyed = true;
		this.doc.off("update", this.onLocalUpdate);
		this.offStatus();
		if (this.conn.unregister(this.name, this.handler) && this.started) this.conn.send({ type: Msg.Unsub, doc: this.name });
	}
}
