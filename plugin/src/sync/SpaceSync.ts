/**
 * Synchronisiert einen Vault mit einem Space: Index, Dateien, Editoren, Anhänge.
 */
import { TFile, TFolder, type App, type TAbstractFile, type EventRef } from "obsidian";
import * as Y from "yjs";
import type { Connection } from "../net/Connection";
import { INDEX_DOC, Msg, splitDocName } from "../net/protocol";
import { DocManager } from "../docs/DocManager";
import { REMOTE, type DocSession } from "../docs/DocSession";
import type { LocalStore } from "../docs/LocalStore";
import { kindForPath, newDocId, VaultIndex, type IndexEntry } from "../docs/VaultIndex";
import { sha256Hex } from "../disk/diff";
import { DiskBridge, LOCAL as FROM_DISK } from "../disk/DiskBridge";
import { encodeInkDoc } from "../ink/inkDoc";
import { Source, type Author } from "../blame/authorship";
import { EditorBinder } from "../editor/EditorBinder";
import { BlobSync } from "../blobs/BlobSync";
import type { SpaceKey } from "../crypto/e2ee";
import type { Transfer } from "../blobs/TransferGuard";
import { AdaptiveLimiter, Limiter } from "./limiter";
import { referencingNotesMany } from "./references";

/** Ein gelöschter Anhang, auf den Notizen noch verweisen. */
export interface ReferencedDelete {
	path: string;
	/** Wer gelöscht hat (Benutzerkennung); `local`: auf diesem Gerät. */
	by?: string;
	local: boolean;
	notes: string[];
}

export interface SpaceSyncOptions {
	app: App;
	conn: Connection;
	store: LocalStore;
	space: string;
	ignore: RegExp[];
	user(): { id: string; name: string; color: string };
	http(): { base: string; token: string; headers: Record<string, string> };
	log?(msg: string): void;
	/** Ende-zu-Ende-verschlüsselter Space: Schlüssel (sonst null). */
	key?: SpaceKey | null;
	/** Eine große Übertragung kam beim letzten Lauf nicht zu Ende (App beendet) und wird nun übersprungen. */
	onTransferLost?(t: Transfer): void;
	/**
	 * Anhänge wurden gelöscht, die Notizen noch verwenden (etwa als Ink-Hintergrund, den Obsidian nicht als Link
	 * erkennt). `restore` holt alle zurück, auf allen Geräten; fehlt bei Nur-Lese-Zugriff.
	 */
	onReferencedDelete?(items: ReferencedDelete[], restore: (() => number) | null): void;
	/** Wer gerade schreibt (Blame); null = noch unbekannt. Fehlt: keine Autorenschaft erfassen. */
	author?(): Author | null;
	/**
	 * Einmaliger Hinweis je Notiz. `file`: Datei lässt sich hier nicht lesen oder schreiben; `content`: Das Gerät, das sie
	 * angelegt hat, hat den Inhalt nie hochgeladen, sie wird deshalb noch nicht geteilt.
	 */
	onStuck?(kind: "file" | "content", paths: string[]): void;
	/** Partner-Plugin (Live-API): lokaler Stand einer Datei steckt im Begleit-Dokument → keine Konfliktkopie. */
	represented?(path: string, hash: string): boolean;
}

/** Standard-Ignorierliste (zusätzlich zu den Einstellungen). */
export const DEFAULT_IGNORE = [
	/^\.obsidian\//,
	/^\.trash\//,
	/(^|\/)\.git\//,
	/(^|\/)node_modules\//,
	/\.tmp\.\d+\.[0-9a-f]+$/, // Atomic-Write-Temp-Dateien (Claude Code u. a.)
	/(^|\/)\.DS_Store$/,
];

/**
 * Gleichzeitige Hintergrund-Abgleiche. Notizen warten fast nur auf das Netz (Abo → Step2, eine Rundlaufzeit), daher
 * viele parallel (siehe AdaptiveLimiter); Anhänge liegen beim Übertragen ganz im Speicher (siehe TransferGuard), daher wenige.
 */
const BLOB_PARALLEL = 4;
/** So lange nach der letzten Arbeit wird der erreichte Stand (Sequenznummer, Dateistände) gespeichert. */
const SETTLE_DELAY = 400;
/** Dateistände erst ab so vielen abgeglichenen Dateien neu speichern (die Liste umfasst den ganzen Vault). */
const STATS_EVERY = 20;
/** Fremde Löschungen sammeln, bis so lange keine weitere kommt (ms). */
const DELETE_GATHER = 40;
/** So lange nach dem Schließen einer Notiz werden Datei und Doc verglichen (ms); das Doc ist noch geladen. */
const CLOSE_DELAY = 1000;
/** So lange nach dem Verbinden beginnt der einmalige Vollabgleich (siehe `recover`), nach Fehlschlägen erneut. */
const RECOVER_DELAY = 5000;
const RECOVER_RETRY = 300_000;
/** Pause zwischen zwei Portionen davon (ms): Er soll nicht zu bemerken sein. */
const RECOVER_PAUSE = 100;
/** Höchstens so viele auf einmal: Der Server hält jedes Doc danach noch eine Weile im Speicher. */
const RECOVER_BATCH = 64;
/** So lange gilt ein fremder Eintrag als eben erst angelegt (siehe `DiskBridge.justCreated`). */
const ENTRY_NEW = 10_000;
/** So lange darf der Inhalt einer eingetragenen Notiz fehlen, bevor es einen Hinweis gibt. */
const CONTENT_WAIT = 300_000;
/** So viele IndexedDB-Lesezugriffe bzw. Datei-Hashes beim Scan gleichzeitig. */
const SCAN_PARALLEL = 32;

/** `fn` für alle Elemente, höchstens `n` gleichzeitig. */
async function eachLimited<T>(items: T[], n: number, fn: (x: T) => Promise<void>) {
	let i = 0;
	const worker = async () => {
		while (i < items.length) await fn(items[i++]);
	};
	await Promise.all(Array.from({ length: Math.min(n, items.length) }, worker));
}

/**
 * Anderswo gelöschter Eintrag (`prev` = Stand vor dem Löschen). `file`: seine Datei, als die Löschung ankam; `null`: keine
 * oder die eines anderen Eintrags. Nur genau dieses Objekt wird weggeräumt, nie eine inzwischen neue Datei am selben Pfad.
 */
type RemoteDelete = [id: string, d: { entry: IndexEntry; prev: IndexEntry; file: TFile | null }];

/** Prüfwert über die gespeicherten Dateistände. */
function fingerprint(stats: Record<string, [number, number]>): string {
	let n = 0;
	let sum = 0;
	for (const k in stats) {
		n++;
		sum = (sum + stats[k][0] + stats[k][1] * 31) % Number.MAX_SAFE_INTEGER;
	}
	return `1:${n}:${sum}`;
}

export class SpaceSync {
	readonly docs: DocManager;
	index!: VaultIndex;
	indexSession!: DocSession;
	bridge!: DiskBridge;
	binder!: EditorBinder;
	blobs!: BlobSync;
	private refs: EventRef[] = [];
	private offs: (() => void)[] = [];
	private limiter = new AdaptiveLimiter();
	private blobLimiter = new Limiter(BLOB_PARALLEL);
	/** Abgleiche, die noch in der Warteschlange stehen (ein weiterer Anlass ändert nichts, sie lesen beim Start alles neu). */
	private queuedReconciles = new Set<string>();
	/** docIds, deren lokaler Stand eine Grundlage (`base`) hat – einmal gesehen, bleibt das so. */
	private based = new Set<string>();
	/** Zuletzt gemeldete Sequenznummer. */
	private refreshScheduled = false;
	private seq = 0;
	/**
	 * Bis hierhin ist alles Gemeldete verarbeitet oder in `incomplete` vermerkt. Nur dieser Wert wird gespeichert und zum
	 * Nachholen benutzt: Liefe er voraus, fehlten nach einem Absturz oder Verbindungsabbruch Änderungen in den Dateien.
	 */
	private seqDone = 0;
	/**
	 * docIds, deren letzter Abgleich nicht vollständig war (Server nicht erreicht, Dateifehler) → erneut versuchen. Steht vor
	 * `seq` in den Metadaten: Eine einzelne nicht anlegbare Datei hält die Nummer sonst für immer an.
	 */
	private incomplete = new Set<string>();
	/** Zuletzt gespeicherte Fassung davon. */
	private incompleteSaved = "";
	/** Seit dem letzten Speichern der Dateistände abgeglichene Dateien. */
	private statsStale = 0;
	/** Anderswo gelöschte Einträge, deren Dateien hier noch wegzuräumen sind (`prev` = Eintrag vor dem Löschen). */
	private remoteDeletes = new Map<string, RemoteDelete[1]>();
	private deletesWaiting = false;
	private settleTimer: number | null = null;
	private recoverTimer: number | null = null;
	private recovering = false;
	/** Neu eingerichtet: Hier gibt es nichts, was eine ältere Version versäumt haben könnte. */
	private fresh = false;
	private scanned = false;
	/** Der erste Abgleich nach dem Einrichten ist durch. */
	private filled = false;
	/** Wann ein fremder Eintrag hier ankam, sofern er im laufenden Betrieb dazukam. */
	private arrived = new Map<string, number>();
	private remoteTimers = new Map<string, number>();
	/** Von der InkBridge gesetzt, wenn Ink Blocks `api.exclusive` anbietet. */
	inkExclusive: (<T>(path: string, fn: () => Promise<T>) => Promise<T>) | null = null;
	origin = "";
	private started = false;
	private scanning: Promise<void> | null = null;
	/** Für Tests/Statusanzeige: laufende Hintergrundarbeit. */
	pending = 0;
	private idleWaiters: (() => void)[] = [];
	/** Gelöschte Anhänge (docId → Angaben), gesammelt und kurz danach auf Verweise geprüft. */
	private deleted = new Map<string, { path: string; by?: string; local: boolean }>();
	private deletedTimer: number | null = null;

	constructor(readonly o: SpaceSyncOptions) {
		this.docs = new DocManager(o.conn, o.store, o.space, o.key ?? null);
		const author = o.author;
		this.docs.onAnswer = (ms, ok) => this.limiter.answered(ms, ok);
		this.docs.readOnly = () => this.role() === "read";
		if (author) this.docs.authorship = { who: () => author(), sourceOf: (origin) => (origin === FROM_DISK ? Source.File : Source.Editor) };
	}

	private log(msg: string) {
		this.o.log?.(msg);
	}

	async start() {
		const { app, conn, store, space } = this.o;
		if ((await store.getMeta(`seq:${space}`)) === undefined && (await store.getMeta(`stats:${space}`)) === undefined) this.fresh = !(await store.names(`${space}/`)).length;
		this.indexSession = await this.docs.acquire(INDEX_DOC, { awareness: true });
		this.index = new VaultIndex(this.indexSession.doc, () => this.o.user().id);
		const stored = this.fresh ? null : new Set(this.index.files.keys());
		this.origin = (await this.o.store.getMeta<string>("origin")) ?? "";
		if (!this.origin) {
			this.origin = newDocId();
			await this.o.store.setMeta("origin", this.origin);
		}
		this.bridge = new DiskBridge(app, this.docs, this.index, {
			isBound: (p) => this.binder?.isBound(p) ?? false,
			isOpening: (p) => this.binder?.isOpening(p) ?? false,
			origin: () => this.origin,
			// Beim Einrichten nicht: Dann stammt eine abweichende Datei eher von einem anderen Programm (Git, Syncthing).
			arrivedWith: (id, at) => at - (this.arrived.get(id) ?? -Infinity) < ENTRY_NEW,
			readOnly: () => this.role() === "read",
			exclusive: <T,>(path: string, fn: () => Promise<T>) => (this.inkExclusive ? this.inkExclusive(path, fn) : fn()),
			queueReconcile: (id) => this.trackReconcile(id),
			restore: (id) => {
				const e = this.index.get(id);
				if (e?.kind !== "blob") this.trackReconcile(id);
				else if (e.hash) this.track(() => this.blobs.fetch(e.path, e.hash!), "blob");
			},
		});
		this.blobs = new BlobSync(app, this.index, this.bridge, this.o.store, this.o.space, this.o.http, this.o.key ?? null, (t) => this.o.onTransferLost?.(t));
		this.blobs.represented = (path, hash) => this.o.represented?.(path, hash) ?? false;
		this.binder = new EditorBinder({
			app,
			docs: this.docs,
			docIdFor: (f) => (kindForPath(f.path) === "md" && this.syncable(f.path) ? this.index.idForPath(f.path) : undefined),
			prepare: (id) => this.bridge.reconcile(id),
			abandoned: (id) => this.trackReconcile(id),
			localUser: this.o.user,
			readOnly: () => this.role() === "read",
			onUnbound: (_path, id) => this.closed(id),
		});
		const open = (await this.o.store.getMeta<string[]>(`incomplete:${this.o.space}`)) ?? [];
		for (const id of open) this.incomplete.add(id);
		this.incompleteSaved = open.join();
		for (const k of (await this.o.store.getMeta<string[]>(`told:${this.o.space}`)) ?? []) this.told.add(k);
		this.seq = this.seqDone = (await this.o.store.getMeta<number>(`seq:${this.o.space}`)) ?? 0;
		// Remote-Änderung an einem geladenen, aber nicht im Editor offenen Doc → Datei nachziehen.
		this.docs.onRemoteUpdate = (docId) => {
			if (docId === INDEX_DOC) return;
			const e = this.index.get(docId);
			if (!e || e.del || e.kind === "blob" || this.binder.isBound(e.path)) return;
			this.reconcileLater(docId, 250);
		};

		this.index.files.observe((ev, tr) => {
			if (tr.origin !== REMOTE) return;
			// Pfade, um die gerade ein Namenskonflikt besteht: erst auflösen, dann den Gewinner holen.
			const contested = new Set(this.index.conflicts().map(([, e]) => e.path));
			const isNewAt = (id: string, path: string) => {
				const old = ev.changes.keys.get(id)?.oldValue as IndexEntry | undefined;
				return ev.changes.keys.has(id) && !(old && !old.del && old.path === path);
			};
			for (const [id, change] of ev.changes.keys) {
				const entry = this.index.get(id);
				const prev = change.oldValue as IndexEntry | undefined;
				if (!entry?.del || !prev || prev.del) continue;
				// Gehörte der Pfad schon vorher einem anderen Eintrag (Namenskonflikt), ist die Datei dessen.
				const owner = this.index.idForPath(prev.path);
				const file = !owner || isNewAt(owner, prev.path) ? app.vault.getFileByPath(prev.path) : null;
				this.queueRemoteDelete(id, { entry, prev, file });
			}
			this.deleteReplaced();
			for (const [id, change] of ev.changes.keys) {
				const entry = this.index.get(id);
				if (!entry) continue;
				let prev = change.oldValue as IndexEntry | undefined;
				if (!prev && !entry.del && (this.filled || !this.fresh)) this.arrived.set(id, Date.now());
				if (entry.del && prev && !prev.del) continue;
				// Löschung zurückgenommen, bevor sie hier ausgeführt wurde: Die Datei liegt noch am alten Platz.
				const waiting = this.remoteDeletes.get(id);
				if (waiting && !entry.del) {
					this.remoteDeletes.delete(id);
					prev = waiting.prev;
				}
				if (!entry.del && contested.has(entry.path)) continue;
				const apply = async () => {
					// Räumt noch eine Löschung diesen Pfad frei, zuerst die: Sonst fände der neue Eintrag die alte Datei vor.
					await this.deleting.get(entry.path);
					await this.applyRemoteEntry(id, entry, prev);
				};
				this.track(apply, entry.kind === "blob" ? "blob" : "doc");
			}
			if (contested.size) this.track(() => this.resolveConflicts());
			this.scheduleRefresh();
		});
		// Ein schneller Server hat womöglich schon geantwortet, bevor der Beobachter angemeldet war.
		if (stored) for (const id of this.index.files.keys()) if (!stored.has(id)) this.arrived.set(id, Date.now());

		this.offs.push(
			conn.onChanges((space, seq, names) => {
				if (space !== this.o.space) return;
				for (const n of names) {
					const { docId } = splitDocName(n);
					if (docId === INDEX_DOC) continue;
					const e = this.index.get(docId);
					if (!e || e.del || e.kind === "blob") continue;
					if (this.binder.isBound(e.path)) continue;
					this.trackReconcile(docId);
				}
				if (seq > this.seq) this.seq = seq;
				this.scheduleSettle();
			}),
			conn.onStatus((s) => {
				if (s === "online") void this.onOnline();
			}),
			// Update kreuzte sich mit unserem Abmelden: Für den Server war es zugestellt, er meldet es nicht noch einmal.
			conn.onUnclaimed((name) => {
				const { space, docId } = splitDocName(name);
				if (space === this.o.space) this.docs.onRemoteUpdate?.(docId);
			}),
		);

		const v = app.vault;
		this.refs.push(
			v.on("create", (f) => this.onCreate(f)),
			v.on("modify", (f) => this.onModify(f)),
			v.on("delete", (f) => this.onDelete(f)),
			v.on("rename", (f, old) => this.onRename(f, old)),
			app.workspace.on("layout-change", () => this.binder.refresh()),
			app.workspace.on("file-open", () => this.binder.refresh()),
		);
		this.started = true;
		if (conn.status === "online") await this.onOnline();
		else this.binder.refresh();
	}

	private async onOnline() {
		if (!this.started) return;
		this.limiter.reset();
		if ((await this.indexSession.whenSynced(10000)) && this.indexSession.answer) this.limiter.measured(this.indexSession.answer.bytes, this.indexSession.answer.ms);
		this.o.conn.send({ type: Msg.Catchup, space: this.o.space, since: this.seqDone });
		await this.scan();
		this.binder.refresh();
		this.recoverLater(RECOVER_DELAY);
	}

	// ── Einmaliger Vollabgleich nach dem Umstieg ────────────────────────────

	private recoverLater(ms: number) {
		if (this.recoverTimer !== null) window.clearTimeout(this.recoverTimer);
		this.recoverTimer = window.setTimeout(() => {
			this.recoverTimer = null;
			void this.recover().catch((e) => {
				console.warn("[tandem] Vollabgleich", e);
				if (this.started) this.recoverLater(RECOVER_RETRY);
			});
		}, ms);
	}

	/** Nur-Lese-Geräte holen nur; bekommt die Person später Schreibrechte, läuft er mit eigenem Vermerk noch einmal. */
	private recoverKey() {
		return `${this.ro ? "pulled" : "recovered"}:${this.o.space}`;
	}

	/**
	 * Was Versionen bis 0.10.2 liegen ließen, ist lokal nicht zu erkennen: Sie speicherten die Sequenznummer vor dem Abgleich
	 * (beim Beenden mittendrin fehlen fremde Änderungen) und abonnierten vor dem Laden (offline Geändertes kam nie an).
	 * Deshalb einmal jedes vorhandene Doc mit dem Server vergleichen, in beide Richtungen; übertragen wird nur, was fehlt.
	 * Fortschritt steht in `recovered:<space>` (Liste der offenen Docs, am Ende `true`) und übersteht einen Abbruch.
	 */
	private async recover() {
		if (!this.started) return;
		// Nach kurzer Trennung kann der vorige Durchlauf noch auf Antworten warten.
		if (this.recovering) return this.recoverLater(RECOVER_DELAY);
		this.recovering = true;
		try {
			const { store, space } = this.o;
			const key = this.recoverKey();
			const go = () => this.started && this.o.conn.status === "online" && this.recoverKey() === key;
			let open = await store.getMeta<true | string[]>(key);
			if (open === true) return;
			await this.idle();
			// Bezeugt die Dateistände: Sonst sähe der nächste Start nach einem Abbruch wie ein weiterer Umstieg aus.
			await this.settle(true);
			if (!go()) return;
			if (!open) {
				const stored = new Set(await store.names(`${space}/`));
				open = this.index.live().filter(([id, e]) => e.kind === "blob" || stored.has(`${space}/${id}`)).map(([id]) => id);
				await store.setMeta(key, open);
			}
			const failed: string[] = [];
			while (open.length) {
				await this.idle();
				if (!go()) return;
				// Etwas mehr als gerade erlaubt, damit die Drosselung merkt, ob mehr ginge. Offene Notizen warten nicht darauf.
				const n = Math.min(this.limiter.limit, RECOVER_BATCH) + 8;
				const batch = open.slice(0, n);
				const ok = await Promise.all(batch.map((id) => this.recoverOne(id, go).catch((e) => (console.warn("[tandem] Vollabgleich", id, e), false))));
				if (!go()) return;
				// Erst muss gespeichert sein, was ankam: Danach fragt niemand mehr danach.
				await this.docs.flushAllPersists();
				failed.push(...batch.filter((_, i) => !ok[i]));
				open = open.slice(n);
				await store.setMeta(key, [...open, ...failed]);
				await new Promise((ok) => window.setTimeout(ok, RECOVER_PAUSE));
			}
			if (!go()) return;
			if (failed.length) this.recoverLater(RECOVER_RETRY);
			else await store.setMeta(key, true);
		} finally {
			this.recovering = false;
		}
	}

	/** `true`: erledigt oder nichts (mehr) zu tun. */
	private async recoverOne(id: string, go: () => boolean): Promise<boolean> {
		const e = this.index.get(id);
		if (!e || e.del || !this.syncable(e.path)) return true;
		if (e.kind === "blob") {
			const { path, hash } = e;
			if (!hash || !(await this.blobs.outdated(path, hash))) return true;
			await this.blobLimiter.run(() => this.blobs.catchUp(path, hash));
			return true;
		}
		const same = (doc: Y.Doc, base: string | undefined) => (e.kind === "ink" ? (encodeInkDoc(doc) ?? undefined) : doc.getText("content").toString()) === base;
		const r = await this.limiter.run(async () => (go() ? this.docs.compare(id, same) : null));
		if (!r) return false;
		if (r.stale) {
			this.trackReconcile(id);
			await this.idle();
			if (this.incomplete.has(id)) return false;
		}
		return r.ok;
	}

	private isAlive(id: string) {
		const e = this.index.get(id);
		return !!e && !e.del && e.kind !== "blob";
	}

	get key(): SpaceKey | null {
		return this.o.key ?? null;
	}

	role(): string | undefined {
		return this.o.conn.welcome?.spaces.find((s) => s.id === this.o.space)?.role;
	}

	syncable(path: string) {
		return !DEFAULT_IGNORE.some((r) => r.test(path)) && !this.o.ignore.some((r) => r.test(path));
	}

	private track(fn: () => Promise<void>, lane: "doc" | "blob" = "doc") {
		if (!this.started && this.refs.length) return;
		if (lane === "blob") this.statsStale++;
		this.pending++;
		void (lane === "blob" ? this.blobLimiter : this.limiter)
			.run(fn)
			.catch((e) => console.warn("[tandem]", e))
			.finally(() => {
				this.pending--;
				if (this.pending > 0) return;
				if (this.scanned && this.scanning === null) this.filled = true;
				this.scheduleSettle();
				for (const w of this.idleWaiters.splice(0)) w();
			});
	}

	// ── Erreichten Stand festhalten ─────────────────────────────────────────

	private scheduleSettle() {
		if (this.settleTimer !== null || !this.started) return;
		this.settleTimer = window.setTimeout(() => {
			this.settleTimer = null;
			void this.settle().catch((e) => {
				// Nicht alles gespeichert: Nummer und Dateistände blieben stehen, später erneut.
				console.warn("[tandem] Stand speichern", e);
				if (this.settleTimer === null && this.started) this.settleTimer = window.setTimeout(() => ((this.settleTimer = null), this.scheduleSettle()), 5000);
			});
		}, SETTLE_DELAY);
	}

	/** Sequenznummer und Dateistände speichern – nur, wenn alles bis dahin Gemeldete verarbeitet ist. */
	settle(force = false): Promise<void> {
		// Nacheinander: Zwei gleichzeitige könnten `incomplete` und `seq` aus verschiedenen Ständen speichern.
		const run = this.settling.catch(() => {}).then(() => this.doSettle(force));
		this.settling = run;
		return run;
	}

	private settling: Promise<void> = Promise.resolve();

	private async doSettle(force: boolean) {
		if (this.pending > 0 || this.scanning || !this.started) return;
		for (const id of this.incomplete) {
			const e = this.index.get(id);
			if (e && !e.del) continue;
			this.incomplete.delete(id);
			this.clearRetry(id);
		}
		// Auch, was gleich noch abgeglichen wird: Endet die App vorher, holt es der nächste Start nach.
		const open = [...new Set([...this.incomplete, ...this.remoteTimers.keys()])].sort();
		const seq = this.seq;
		if (seq > this.seqDone || open.join() !== this.incompleteSaved) {
			// Erst die Docs, dann was offen ist, dann die Nummer, die behauptet, dass alles andere gespeichert ist.
			await this.docs.flushAllPersists();
			if (open.join() !== this.incompleteSaved) {
				await this.o.store.setMetaDurable(`incomplete:${this.o.space}`, open);
				this.incompleteSaved = open.join();
			}
			if (seq > this.seqDone) {
				await this.o.store.setMeta(`seq:${this.o.space}`, seq);
				this.seqDone = Math.max(this.seqDone, seq);
			}
		}
		// Während des Speicherns kam Arbeit dazu: Deren Dateistände wären noch nicht abgeglichen.
		if (this.pending > 0 || this.scanning) return;
		if (this.statsStale >= (force ? 1 : STATS_EVERY)) await this.saveStats();
	}

	/**
	 * Dateistände (mtime, Größe) aller abgeglichenen Dateien. Eine Datei ohne fertigen Abgleich fehlt hier und gilt beim
	 * nächsten Start als geändert. `settled` bezeugt das für genau diese Liste (ältere Versionen schrieben sie vorab).
	 */
	private async saveStats() {
		const { app, store, space } = this.o;
		const next: Record<string, [number, number]> = {};
		for (const f of app.vault.getFiles()) {
			if (!this.syncable(f.path)) continue;
			const id = this.index.idForPath(f.path);
			const e = id ? this.index.get(id) : undefined;
			if (id && e && e.kind !== "blob" && (!this.based.has(id) || this.incomplete.has(id))) continue;
			next[f.path] = [f.stat.mtime, f.stat.size];
		}
		this.statsStale = 0;
		await this.docs.flushAllPersists();
		await store.setMetas({ [`stats:${space}`]: next, [`settled:${space}`]: fingerprint(next) });
	}

	/** Datei ⇄ Doc abgleichen lassen; steht schon ein Abgleich dieses Docs aus, genügt der. */
	private reconcileLater(id: string, ms: number) {
		const t = this.remoteTimers.get(id);
		if (t !== undefined) window.clearTimeout(t);
		this.remoteTimers.set(
			id,
			window.setTimeout(() => {
				this.remoteTimers.delete(id);
				this.trackReconcile(id);
			}, ms),
		);
	}

	/**
	 * Notiz nicht mehr gekoppelt: Was zuletzt ankam, steht womöglich nur im Doc – der Editor zeigte schon etwas anderes oder
	 * war schon gespeichert, und solange er gekoppelt war, glich niemand ab. Obsidian darf vorher zu Ende speichern. Das Doc
	 * ist dann noch geladen und abonniert, es entsteht also kein Verkehr.
	 */
	private closed(id: string) {
		if (this.started) this.reconcileLater(id, CLOSE_DELAY);
	}

	private trackReconcile(id: string) {
		if (this.queuedReconciles.has(id) || (!this.started && this.refs.length)) return;
		this.queuedReconciles.add(id);
		this.track(() => {
			this.queuedReconciles.delete(id);
			return this.reconcileNow(id);
		});
	}

	private async reconcileNow(id: string) {
		this.incomplete.add(id);
		const ok = await this.bridge.reconcile(id);
		if (ok === false) return this.retryLater(id);
		this.incomplete.delete(id);
		this.clearRetry(id);
		if (this.bridge.contentMissing?.has(id)) this.checkContentLater();
		if (ok) {
			this.based.add(id);
			this.binder?.retry(id);
		}
		this.statsStale++;
	}

	/** Unvollständige Abgleiche auch bei stehender Verbindung wiederholen, mit wachsendem Abstand. */
	private retries = new Map<string, { tries: number; timer: number | null }>();

	private retryLater(id: string) {
		const r = this.retries.get(id) ?? { tries: 0, timer: null };
		const file = this.bridge.fileErrors?.has(id) ?? false;
		// Kurz gesperrt ist normal, erst wiederholtes Scheitern ist eine Nachricht wert.
		if (file && r.tries >= 3) this.tell("file", [id]);
		// Offline erledigt es der Scan beim nächsten Verbinden.
		if (r.timer !== null || !this.started || this.o.conn.status !== "online") return;
		r.timer = window.setTimeout(() => {
			r.timer = null;
			if (this.incomplete.has(id) && this.o.conn.status === "online") this.trackReconcile(id);
		}, Math.min(file ? 3_600_000 : 60_000, 2000 * 2 ** r.tries++));
		this.retries.set(id, r);
	}

	/** Schon gegebene Hinweise (`art:docId:pfad`), auch über Neustarts hinweg. */
	private told = new Set<string>();
	private contentTimer: number | null = null;

	private tell(kind: "file" | "content", ids: string[]) {
		const paths: string[] = [];
		for (const id of ids) {
			const path = this.index.get(id)?.path;
			const k = `${kind}:${id}:${path}`;
			if (!path || this.told.has(k)) continue;
			this.told.add(k);
			paths.push(path);
		}
		if (!paths.length) return;
		this.log(`${kind === "file" ? "Datei nicht les- oder schreibbar" : "Inhalt noch nicht hochgeladen"}: ${paths.join(", ")}`);
		this.o.onStuck?.(kind, paths);
		void this.o.store.setMeta(`told:${this.o.space}`, [...this.told]).catch((e) => console.warn("[tandem] Hinweis merken", e));
	}

	/** Meist folgt der Inhalt dem Eintrag nach Sekunden; fehlt er nach Minuten noch, einmal darauf hinweisen. */
	private checkContentLater() {
		if (this.contentTimer !== null || !this.started) return;
		this.contentTimer = window.setTimeout(() => {
			this.contentTimer = null;
			this.tell("content", [...this.bridge.contentMissing].filter((id) => this.isAlive(id)));
		}, CONTENT_WAIT);
	}

	private clearRetry(id: string) {
		const t = this.retries.get(id)?.timer;
		if (t != null) window.clearTimeout(t);
		this.retries.delete(id);
	}

	/** Übersprungene Anhänge erneut übertragen (Einstellungen). */
	async retrySkipped() {
		for (const t of await this.blobs.guard.clear()) {
			if (t.dir === "down" && t.hash) {
				const hash = t.hash;
				this.track(() => this.blobs.fetch(t.path, hash), "blob");
			} else if (t.dir === "up") {
				const file = this.o.app.vault.getFileByPath(t.path);
				if (file) this.track(() => this.blobs.upload(file), "blob");
			}
		}
	}

	/** Wartet, bis keine Hintergrundarbeit mehr läuft (Tests, Statusanzeige). */
	idle(): Promise<void> {
		if (this.pending === 0 && !this.scanning) return Promise.resolve();
		return new Promise((ok) => this.idleWaiters.push(ok));
	}

	/**
	 * Vollabgleich Platte ⇄ Index: neue lokale Dateien eintragen, fehlende anlegen,
	 * geänderte Dateien (mtime/size seit dem letzten Lauf) abgleichen.
	 */
	scan(): Promise<void> {
		if (this.scanning) return this.scanning;
		this.scanning = this.doScan().finally(() => {
			this.scanning = null;
			this.scheduleSettle();
			if (this.pending === 0) for (const w of this.idleWaiters.splice(0)) w();
		});
		return this.scanning;
	}

	private async doScan() {
		const { app, store, space } = this.o;
		const saved = await store.getMeta<Record<string, [number, number]>>(`stats:${space}`);
		const stats = saved ?? {};
		// Diese Liste stammt aus `saveStats`: Jede unveränderte Datei darin hat eine Grundlage, einzeln nachsehen entfällt.
		const settled = (await store.getMeta<string>(`settled:${space}`)) === fingerprint(stats);
		if (!this.scanned) {
			if (this.fresh) await store.setMeta(this.recoverKey(), true);
			// Zuletzt lief hier eine ältere Version: Der Vollabgleich beginnt (wieder) von vorn.
			else if (saved && !settled) for (const k of ["recovered", "pulled"]) await store.setMeta(`${k}:${space}`, undefined);
		}
		this.scanned = true;
		const files = app.vault.getFiles().filter((f) => this.syncable(f.path));
		const ro = this.role() === "read";
		const fresh: { path: string; kind: ReturnType<typeof kindForPath>; hash?: string }[] = [];
		const unknown: TFile[] = [];
		for (const f of files) {
			if (ro || this.index.idForPath(f.path)) continue;
			const kind = kindForPath(f.path);
			// Datei wurde anderswo gelöscht, ist hier aber noch da: geändert → wiederherstellen, sonst Löschung übernehmen.
			const dead = this.index.deletedIdForPath(f.path);
			if (dead) {
				const e = this.index.get(dead)!;
				const rec = await store.get(`${space}/${dead}`);
				let changed: boolean;
				if (kind === "blob") changed = await this.blobs.changedLocally(f);
				else changed = rec?.base === undefined || (await app.vault.read(f)) !== rec.base || (rec.edited ?? 0) > e.ts;
				if (changed) {
					this.log(`${f.path}: nach dem Löschen noch bearbeitet → wiederhergestellt`);
					this.index.update(dead, { del: false });
				} else await this.bridge.trash(f.path);
				continue;
			}
			unknown.push(f);
		}
		// Neue Dateien lesen und hashen – parallel (Erstimport: Tausende Dateien).
		await eachLimited(unknown, SCAN_PARALLEL, async (f) => {
			const kind = kindForPath(f.path);
			if (kind === "blob") return void fresh.push({ path: f.path, kind });
			try {
				fresh.push({ path: f.path, kind, hash: await sha256Hex(await app.vault.read(f)) });
			} catch (e) {
				// Inzwischen gelöscht/umbenannt: Das melden die Vault-Ereignisse, der Scan läuft weiter.
				console.warn("[tandem] Scan", f.path, e);
			}
		});
		let added = 0;
		this.index.doc.transact(() => {
			for (const n of fresh) {
				if (this.index.idForPath(n.path)) continue;
				this.index.add(n.path, n.kind, n.hash ? { hash: n.hash, origin: this.origin } : { origin: this.origin });
				added++;
			}
		});
		if (added) this.log(`${added} neue Datei(en) eingetragen`);
		await this.resolveConflicts();
		const all = app.vault.getFiles().filter((f) => this.syncable(f.path));
		// Unveränderte Notizen ohne gespeicherte Grundlage (z. B. Abgleich vor dem Beenden nicht fertig) brauchen einen
		// Abgleich – ebenso Dateien, die von ihrer Grundlage abweichen: Ältere Versionen vermerkten den Dateistand, bevor er
		// abgeglichen war. Der Dateivergleich ist nur einmal nach dem Umstieg nötig, danach bürgt `settled`.
		const check: [string, TFile][] = [];
		for (const f of all) {
			const old = stats[f.path];
			if (!old || old[0] !== f.stat.mtime || old[1] !== f.stat.size) continue;
			const id = this.index.idForPath(f.path);
			if (!id || this.based.has(id) || this.index.get(id)?.kind === "blob") continue;
			if (settled) this.based.add(id);
			else check.push([id, f]);
		}
		await eachLimited(check, SCAN_PARALLEL, async ([id, f]) => {
			const rec = await store.get(`${space}/${id}`);
			if (rec?.base === undefined) return;
			// Nicht lesbar oder verändert: Der Abgleich kümmert sich darum.
			if ((await app.vault.read(f).catch(() => null)) === rec.base) this.based.add(id);
		});
		for (const f of all) {
			const old = stats[f.path];
			const changed = !old || old[0] !== f.stat.mtime || old[1] !== f.stat.size;
			const id = this.index.idForPath(f.path);
			if (!id) continue;
			const e = this.index.get(id)!;
			if (e.kind === "blob") {
				// Absturz beim Schreiben eines Downloads: Datei womöglich halb → neu laden, nie hochladen.
				if (this.blobs.interrupted(f.path)) {
					this.track(() => this.blobs.repair(f.path), "blob");
					continue;
				}
				if (ro) continue;
				if (changed || !e.hash || this.blobs.pendingUploads.has(f.path)) this.track(() => this.blobs.upload(f), "blob");
			} else if (changed || !this.based.has(id) || this.incomplete.has(id)) {
				this.trackReconcile(id);
			}
		}
		// Im Index, aber lokal fehlend → anlegen (sofern nicht absichtlich gelöscht – das meldet onDelete).
		for (const [id, e] of this.index.live()) {
			if (!this.syncable(e.path) || app.vault.getAbstractFileByPath(e.path)) continue;
			if (this.index.idForPath(e.path) !== id) continue;
			if (e.kind === "blob") {
				if (e.hash) this.track(() => this.blobs.fetch(e.path, e.hash!), "blob");
			} else this.trackReconcile(id);
		}
		if (!settled) this.statsStale = Math.max(this.statsStale, STATS_EVERY);
	}

	/** Mehrere Index-Änderungen hintereinander: nur einmal nach offenen Editoren sehen. */
	private scheduleRefresh() {
		if (this.refreshScheduled) return;
		this.refreshScheduled = true;
		queueMicrotask(() => {
			this.refreshScheduled = false;
			if (this.started) this.binder.refresh();
		});
	}

	/**
	 * Gleichzeitig (offline) angelegte Dateien mit gleichem Pfad: Die kleinere docId behält den Pfad.
	 * Das Gerät, das den Verlierer angelegt hat, benennt SEINE Datei um („Neu (2).md“) und holt danach
	 * die Fassung des Gewinners an den ursprünglichen Pfad. So geht kein Inhalt verloren.
	 */
	private async resolveConflicts() {
		for (const [id, e] of this.index.conflicts()) {
			if (e.origin !== this.origin) continue;
			const oldPath = e.path;
			const dot = oldPath.lastIndexOf(".");
			let n = 2;
			let p: string;
			do p = `${oldPath.slice(0, dot)} (${n++})${oldPath.slice(dot)}`;
			while (this.index.idForPath(p) || this.o.app.vault.getAbstractFileByPath(p));
			// Bis die Datei umbenannt ist, liegt am alten Pfad noch der Inhalt des Verlierers → dort nicht abgleichen
			await this.bridge.holdWhile(oldPath, async () => {
				this.index.update(id, { path: p });
				if (this.o.app.vault.getFileByPath(oldPath)) await this.bridge.rename(oldPath, p);
			});
			this.log(`Namenskonflikt: ${oldPath} → ${p}`);
			const winner = this.index.idForPath(oldPath);
			if (winner) {
				const w = this.index.get(winner)!;
				if (w.kind === "blob") {
					if (w.hash) this.track(() => this.blobs.fetch(oldPath, w.hash!), "blob");
				} else this.trackReconcile(winner);
			}
		}
	}

	/** Anderswo gelöschte Dateien kurz sammeln: Ein gelöschter Ordner kommt als eine Meldung je Datei an. */
	private queueRemoteDelete(id: string, d: RemoteDelete[1]) {
		if (!this.syncable(d.entry.path)) return;
		this.remoteDeletes.set(id, d);
		if (this.deletesWaiting) return;
		this.deletesWaiting = true;
		this.track(async () => {
			for (let n = -1, i = 0; n !== this.remoteDeletes.size && i < 20; i++) {
				n = this.remoteDeletes.size;
				await new Promise((ok) => window.setTimeout(ok, DELETE_GATHER));
			}
			this.deletesWaiting = false;
			const batch = [...this.remoteDeletes];
			this.remoteDeletes.clear();
			await this.applyRemoteDeletes(batch);
		});
	}

	/**
	 * Gelöscht und am selben Pfad neu angelegt (oder etwas anderes dorthin umbenannt): nicht sammeln, sondern die alte
	 * Datei wegräumen, bevor der neue Eintrag sie als seine eigene liest.
	 */
	private deleteReplaced() {
		const batch: RemoteDelete[] = [];
		for (const [id, d] of this.remoteDeletes) {
			if (!d.file || !this.index.idForPath(d.prev.path)) continue;
			this.remoteDeletes.delete(id);
			batch.push([id, d]);
		}
		if (!batch.length) return;
		const done = this.applyRemoteDeletes(batch);
		this.track(() => done);
	}

	/** Pfade, deren Datei eine laufende Löschung gerade wegräumt. */
	private deleting = new Map<string, Promise<void>>();

	private async applyRemoteDeletes(batch: RemoteDelete[]) {
		const paths = batch.map(([, { prev }]) => prev.path);
		const done = this.bridge.holdAll(paths, () => this.removeDeleted(batch));
		const settled = done.catch(() => {});
		for (const p of paths) this.deleting.set(p, settled);
		try {
			await done;
		} finally {
			for (const p of paths) {
				if (this.deleting.get(p) === settled) this.deleting.delete(p);
				// Abgleiche dieses Pfads wurden solange übersprungen.
				const owner = this.index.idForPath(p);
				if (owner && this.index.get(owner)?.kind !== "blob") this.trackReconcile(owner);
			}
			// Nachbearbeitet zurückgeholt, obwohl der Pfad neu vergeben ist: beide behalten.
			if (this.index.conflicts().length) this.track(() => this.resolveConflicts());
		}
	}

	private async removeDeleted(batch: RemoteDelete[]) {
		const gone: RemoteDelete[] = [];
		await eachLimited(batch, SCAN_PARALLEL, async (x) => {
			const [id, { entry, prev }] = x;
			try {
				if (entry.kind === "blob" || !(await this.editedSince(id, entry, prev))) gone.push(x);
			} catch (e) {
				// Nicht prüfbar: Datei lieber stehen lassen.
				console.warn("[tandem] Löschen prüfen", prev.path, e);
			}
		});
		// Inzwischen zurückgeholt, oder liegt dort eine andere Datei? Ein neuer Eintrag am selben Pfad schützt die alte
		// Datei dagegen nicht: Bliebe sie liegen, übernähme er ihren Inhalt und überschriebe damit den neuen.
		const paths = gone.filter(([id, { prev, file }]) => this.index.get(id)?.del && file && this.o.app.vault.getFileByPath(prev.path) === file);
		await this.bridge.trashAll(paths.map(([, { prev }]) => prev.path));
		for (const [id, { entry, prev }] of paths) {
			if (entry.kind !== "blob") continue;
			this.blobs.forget(prev.path);
			this.noteDeleted(id, prev.path, entry.by, false);
		}
		this.binder.refresh();
	}

	/** Hier nach dem Löschzeitpunkt noch bearbeitet (z. B. offline)? Dann gewinnt die Änderung. */
	private async editedSince(id: string, entry: IndexEntry, prev: IndexEntry): Promise<boolean> {
		await this.docs.flushPersist(id);
		const rec = await this.o.store.get(`${this.o.space}/${id}`);
		const f = this.o.app.vault.getFileByPath(prev.path);
		const pendingDisk = f && rec?.base !== undefined && (await this.o.app.vault.read(f)) !== rec.base;
		if ((rec?.edited ?? 0) <= entry.ts && !pendingDisk) return false;
		this.log(`${prev.path}: nach dem Löschen noch bearbeitet → wiederhergestellt`);
		this.index.update(id, { del: false, path: prev.path });
		return true;
	}

	private async applyRemoteEntry(id: string, entry: IndexEntry, prev: IndexEntry | undefined) {
		if (!this.syncable(entry.path)) return;
		if (entry.kind === "blob") {
			if (entry.del) return;
			const owner = prev ? this.index.idForPath(prev.path) : undefined;
			if (prev && !prev.del && prev.path !== entry.path && (!owner || owner === id)) {
				await this.bridge.rename(prev.path, entry.path);
				this.blobs.renamed(prev.path, entry.path);
			}
			if (entry.hash && (!prev || prev.hash !== entry.hash || !this.o.app.vault.getFileByPath(entry.path))) {
				await this.blobs.fetch(entry.path, entry.hash, entry.parent);
			}
			return;
		}
		if (prev && !prev.del && prev.path !== entry.path) this.binder.renamed(prev.path, entry.path);
		await this.bridge.materialize(id, entry, prev);
	}

	// ── Vault-Ereignisse (lokal) ────────────────────────────────────────────

	private get ro() {
		return this.role() === "read";
	}

	/** Pfade, deren neue Datei gerade hochgeladen wird und noch nicht eingetragen ist. */
	private seeding = new Map<string, Promise<void>>();

	private onCreate(f: TAbstractFile, created = true) {
		if (this.ro) return;
		if (!(f instanceof TFile) || !this.syncable(f.path) || this.bridge.isOwnWrite(f.path)) return;
		const kind = kindForPath(f.path);
		if (kind === "blob") return this.track(() => this.blobs.upload(f), "blob");
		// Sofort vermerken: Der Eintrag eines anderen Geräts kann schon da sein oder gleich kommen.
		if (created) this.bridge.justCreated.set(f.path, { at: Date.now() });
		this.track(async () => {
			const content = await this.o.app.vault.read(f);
			const hash = await sha256Hex(content);
			const extra = { hash, origin: this.origin };
			// Gleich nach dem Anlegen geändert (Vorlagen): nicht ein zweites Doc hochladen.
			for (let p; (p = this.seeding.get(f.path)); ) await p;
			// Verschlüsselt verlangt das Senden erst den Log-Stand, offline gibt es nichts zu beschleunigen.
			if (this.index.idForPath(f.path) || this.docs.key || this.o.conn.status !== "online") return this.reconcileNow(this.index.add(f.path, kind, extra));
			// Neu: erst den Inhalt hochladen, dann eintragen – andere bekommen ihn sofort mit dem Eintrag.
			let id: string | undefined = newDocId();
			const path = f.path;
			const seeded = this.bridge.seedNew(id, kind, content);
			const settled = seeded.catch(() => {});
			this.seeding.set(path, settled);
			try {
				await seeded;
			} catch (e) {
				// Trotzdem eintragen, der Abgleich lädt hoch und wiederholt. Neue Kennung: Was vom Versuch ankam, zählt nicht doppelt.
				console.warn("[tandem] Hochladen", path, e);
				id = undefined;
			} finally {
				if (this.seeding.get(path) === settled) this.seeding.delete(path);
			}
			// Inzwischen gelöscht (das Ereignis fand noch keinen Eintrag vor): nicht eintragen, sonst käme sie zurück.
			if (this.o.app.vault.getFileByPath(f.path) !== f || !this.syncable(f.path)) return;
			// Ob alles ankam und die Datei noch so aussieht, klärt wie sonst ein Abgleich – hinter den übrigen neuen Dateien.
			this.trackReconcile(this.index.add(f.path, kind, extra, id));
		});
	}

	private onModify(f: TAbstractFile) {
		if (this.ro || !(f instanceof TFile) || !this.syncable(f.path)) return;
		const kind = kindForPath(f.path);
		if (kind === "blob") {
			// Nicht anhand des eigenen Schreib-Markers überspringen: Eine echte Änderung kurz nach einem
			// Download (z. B. Excel-Datei aus einem anderen Programm) ginge sonst verloren. Der Upload
			// vergleicht den Hash mit dem Index und tut bei der eigenen Fassung nichts.
			return this.track(() => this.blobs.upload(f), "blob");
		}
		const id = this.index.idForPath(f.path);
		if (!id) return this.onCreate(f, false);
		if (this.binder.isBound(f.path)) {
			// Obsidian hat den Editor gespeichert → neue Grundlage. Wer inzwischen weitertippt, ist dem gespeicherten Stand
			// voraus; Grundlage ist er trotzdem, denn alles daraus steht im Doc. Bliebe die alte stehen, würde der nächste
			// Abgleich das Getippte ein zweites Mal übertragen.
			const s = this.binder.sessionFor(f.path);
			const saved = this.binder.savedText(f.path);
			this.track(async () => {
				const t = await this.o.app.vault.read(f);
				if (t === saved || t === s?.doc.getText("content").toString()) this.docs.setBase(id, t);
			});
			return;
		}
		// Eigenes Schreiben abziehen; das Lesen zählt schon als Arbeit, damit der Dateistand nicht vorher gespeichert wird.
		this.track(async () => {
			// Nicht lesbar (z. B. gerade gesperrt): Der Abgleich wiederholt es, bis es geht.
			const t = await this.o.app.vault.read(f).catch(() => null);
			if (t === null || !this.bridge.isOwnWrite(f.path, t)) this.trackReconcile(id);
		});
	}

	private onDelete(f: TAbstractFile) {
		if (this.ro) return;
		if (!this.syncable(f.path) || this.bridge.isOwnDelete(f.path)) return;
		const id = f instanceof TFile ? this.index.idForPath(f.path) : undefined;
		this.bridge.justCreated.delete(f.path);
		this.index.remove(f.path, f instanceof TFile);
		if (id && this.index.get(id)?.kind === "blob") this.noteDeleted(id, f.path, undefined, true);
		if (f instanceof TFile) this.blobs.forget(f.path);
		this.binder.refresh();
	}

	private onRename(f: TAbstractFile, old: string) {
		if (this.ro) return;
		if (this.bridge.isOwnRename(old, f.path)) return;
		const wasSync = this.syncable(old);
		const isSync = this.syncable(f.path);
		if (wasSync && !isSync) return this.index.remove(old);
		if (!wasSync && isSync) {
			if (f instanceof TFile) this.onCreate(f);
			else if (f instanceof TFolder) void this.scan();
			return;
		}
		if (!isSync) return;
		const created = this.bridge.justCreated.get(old);
		if (created && this.bridge.justCreated.delete(old)) this.bridge.justCreated.set(f.path, created);
		this.index.rename(old, f.path, f instanceof TFile);
		this.statsStale++;
		this.scheduleSettle();
		if (f instanceof TFile) this.blobs.renamed(old, f.path);
		this.binder.renamed(old, f.path);
	}

	/**
	 * Gelöschten Anhang vormerken. Geprüft wird erst nach einer kurzen Pause: Beim Löschen eines ganzen Ordners
	 * verschwinden die Notizen kurz nach den Bildern, und mehrere Löschungen ergeben nur einen Hinweis.
	 */
	private noteDeleted(id: string, path: string, by: string | undefined, local: boolean) {
		if (!this.o.onReferencedDelete) return;
		this.deleted.set(id, { path, by, local });
		if (this.deletedTimer !== null) window.clearTimeout(this.deletedTimer);
		this.deletedTimer = window.setTimeout(() => {
			this.deletedTimer = null;
			void this.checkDeleted().catch((e) => console.warn("[tandem] Verweise prüfen", e));
		}, 2000);
	}

	private async checkDeleted() {
		const batch = [...this.deleted];
		this.deleted.clear();
		const { app } = this.o;
		const notes = app.vault
			.getMarkdownFiles()
			.filter((f) => this.syncable(f.path))
			.map((f) => ({ path: f.path, read: () => app.vault.cachedRead(f) }));
		const stillResolves = (name: string, from: string) => !!app.metadataCache.getFirstLinkpathDest(name, from);
		// Inzwischen wiederhergestellt oder ohne Inhalt auf dem Server: nichts zu melden.
		const gone = batch.filter(([id, d]) => {
			const e = this.index.get(id);
			return e?.del && e.hash && !app.vault.getAbstractFileByPath(d.path);
		});
		// Ein Durchgang über alle Notizen für alle gelöschten Anhänge (Ordner mit vielen Bildern gelöscht).
		const refsByPath = await referencingNotesMany([...new Set(gone.map(([, d]) => d.path))], notes, stillResolves);
		const items: (ReferencedDelete & { id: string })[] = [];
		for (const [id, d] of gone) {
			const refs = refsByPath.get(d.path) ?? [];
			if (refs.length) items.push({ id, ...d, notes: refs });
		}
		if (!items.length) return;
		for (const i of items) this.log(`${i.path}: gelöscht${i.local ? "" : ` von ${i.by ?? "?"}`}, wird aber noch verwendet in ${i.notes.join(", ")}`);
		const restore = this.ro ? null : () => items.filter((i) => this.restoreBlob(i.id)).length;
		this.o.onReferencedDelete?.(
			items.map(({ id: _id, ...rest }) => rest),
			restore,
		);
	}

	/** Gelöschten Anhang zurückholen (Index-Eintrag wieder lebendig → alle Geräte laden ihn). */
	restoreBlob(id: string): boolean {
		const e = this.index.get(id);
		if (!e?.del || !e.hash || this.index.idForPath(e.path)) return false;
		this.index.update(id, { del: false });
		const hash = e.hash;
		this.track(() => this.blobs.fetch(e.path, hash), "blob");
		this.log(`${e.path}: wiederhergestellt`);
		return true;
	}

	async stop() {
		await this.settle(true).catch((e) => console.warn("[tandem] Stand speichern", e));
		this.started = false;
		if (this.settleTimer !== null) window.clearTimeout(this.settleTimer);
		if (this.recoverTimer !== null) window.clearTimeout(this.recoverTimer);
		this.settleTimer = this.recoverTimer = null;
		for (const id of [...this.retries.keys()]) this.clearRetry(id);
		if (this.contentTimer !== null) window.clearTimeout(this.contentTimer);
		this.contentTimer = null;
		if (this.deletedTimer !== null) window.clearTimeout(this.deletedTimer);
		this.deletedTimer = null;
		this.deleted.clear();
		for (const t of this.remoteTimers.values()) window.clearTimeout(t);
		this.remoteTimers.clear();
		for (const r of this.refs) this.o.app.vault.offref(r);
		for (const r of this.refs) this.o.app.workspace.offref(r);
		for (const off of this.offs) off();
		this.binder?.destroy();
		await this.docs.destroy();
	}

	/** Für Tests: aktueller Text eines Docs (aus dem RAM oder lokal). */
	async debugText(path: string): Promise<string | null> {
		const id = this.index.idForPath(path);
		if (!id) return null;
		const s = await this.docs.acquire(id);
		try {
			return s.doc.getText("content").toString();
		} finally {
			this.docs.release(id);
		}
	}
}

export { Y };
