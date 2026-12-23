/**
 * Hält Vault-Dateien und Docs synchron – für alles, was gerade NICHT im Editor gekoppelt ist.
 * (Offene Notizen synchronisiert der Editor selbst; Obsidian speichert sie wie gewohnt.)
 *
 * Grundregel pro Doc: `base` = Dateiinhalt, der zuletzt mit dem Doc übereinstimmte.
 *   Datei ≠ base  → lokale Änderung (Claude Code, git, offline): 3-Wege-Merge ins Doc
 *   Doc   ≠ Datei → Datei schreiben
 */
import { normalizePath, TFile, TFolder, type App } from "obsidian";
import type * as Y from "yjs";
import type { DocManager } from "../docs/DocManager";
import type { IndexEntry, VaultIndex } from "../docs/VaultIndex";
import { kindForPath } from "../docs/VaultIndex";
import { applyInkFile, encodeInkDoc } from "../ink/inkDoc";
import { isBlank, type DocSession } from "../docs/DocSession";
import { rebaseEdits } from "./rebase";
import { applyTextDiff, sha256Hex } from "./diff";

export interface BridgeHooks {
	/** Gerade im Editor gekoppelt? Dann übernimmt der Editor. */
	isBound(path: string): boolean;
	/** Wird gerade im Editor geöffnet (gleich gekoppelt)? Dann nur Datei → Doc, die Datei schreibt danach Obsidian. */
	isOpening?(path: string): boolean;
	/** Ink Blocks kann Änderungen direkt übernehmen (Stufe B), sonst über die Datei. */
	onInkWritten?(path: string): void;
	/** Kennung dieser Installation (siehe IndexEntry.origin). */
	origin(): string;
	/** Nur Lesezugriff: lokale Änderungen nie übernehmen, der Server gewinnt. */
	readOnly(): boolean;
	/** Schreibzugriff auf eine .ink-Datei mit Ink Blocks abstimmen (dessen Speicher-Warteschlange). */
	exclusive?<T>(path: string, fn: () => Promise<T>): Promise<T>;
	/**
	 * Abgleich in die Warteschlange stellen statt ihn sofort abzuwarten (fällt mit schon wartenden Abgleichen
	 * desselben Docs zusammen, z. B. aus der Änderungsliste beim Verbinden).
	 */
	queueReconcile?(docId: string): void;
	/** Kam dieser fremde Eintrag etwa dann an, als hier (`at`) die Datei entstand? */
	arrivedWith?(docId: string, at: number): boolean;
	/** Datei dieses lebenden Eintrags ist beim Wegräumen eines Ordners mit verschwunden → wieder anlegen. */
	restore?(docId: string): void;
}

/** SHA-256 von nichts: Der Eintrag wurde mit einer leeren Datei angelegt. */
const EMPTY_HASH = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/** Eine leer angelegte Datei darf so lange noch von einer Vorlage gefüllt werden und gilt weiter als neu (ms). */
const TEMPLATE_WAIT = 5000;

/** Origin für Änderungen, die aus der Datei auf der Platte stammen (fremde Schreiber, Offline-Bearbeitung). */
export const LOCAL = Symbol("tandem-disk");

function filesIn(dir: TFolder): TFile[] {
	return dir.children.flatMap((c) => (c instanceof TFolder ? filesIn(c) : c instanceof TFile ? [c] : []));
}

/** Alle Pfade eines Ordners, er selbst und Unterordner eingeschlossen. */
function pathsIn(dir: TFolder): string[] {
	return [dir.path, ...dir.children.flatMap((c) => (c instanceof TFolder ? pathsIn(c) : [c.path]))];
}

export class DiskBridge {
	/**
	 * Eigene Dateioperationen, deren Vault-Events ignoriert werden sollen – getrennt nach Art:
	 *   w:<pfad>        Schreiben (Inhalt bzw. null = beliebig bei Binärdateien), läuft nach 2 s ab
	 *   r:<alt>␀<neu>   Umbenennen (einmalig)
	 *   d:<pfad>        Löschen (einmalig)
	 * Ein Schreib-Marker blockiert also nie ein späteres Umbenennen/Löschen durch die Person.
	 */
	private own = new Map<string, { content: string | null; until: number }>();
	private queue = new Map<string, Promise<void>>();

	constructor(
		readonly app: App,
		readonly docs: DocManager,
		readonly index: VaultIndex,
		readonly hooks: BridgeHooks,
	) {}

	/** Hintereinander pro docId, parallel über Docs. */
	run(docId: string, fn: () => Promise<void>): Promise<void> {
		const prev = this.queue.get(docId) ?? Promise.resolve();
		const next = prev.then(fn, fn).catch((e) => console.warn("[tandem] DiskBridge", docId, e));
		this.queue.set(docId, next);
		void next.finally(() => {
			if (this.queue.get(docId) === next) this.queue.delete(docId);
		});
		return next;
	}

	private mark(key: string, content: string | null = null, ms = 2000) {
		this.own.set(key, { content, until: Date.now() + ms });
	}

	private check(key: string, content?: string, consume = false): boolean {
		const m = this.own.get(key);
		if (!m) return false;
		if (m.until < Date.now()) {
			this.own.delete(key);
			return false;
		}
		const hit = m.content === null || content === undefined || m.content === content;
		if (hit && consume) this.own.delete(key);
		return hit;
	}

	/** Eigenes Schreiben (create/modify)? Bei Text wird der Inhalt verglichen. */
	isOwnWrite(path: string, content?: string) {
		return this.check(`w:${path}`, content);
	}
	isOwnRename(from: string, to: string) {
		return this.check(`r:${from}\u0000${to}`, undefined, true);
	}
	isOwnDelete(path: string) {
		return this.check(`d:${path}`, undefined, true) || this.ownFolderDelete(path);
	}

	/**
	 * Pfade, deren Datei gerade einem anderen Eintrag gehört und weggeräumt wird (Namenskonflikt: Index
	 * zeigt schon auf den Gewinner, die Datei ist aber noch die des Verlierers). Abgleiche dort warten.
	 */
	private held = new Set<string>();
	holdWhile<T>(path: string, fn: () => Promise<T>): Promise<T> {
		return this.holdAll([path], fn);
	}
	async holdAll<T>(paths: string[], fn: () => Promise<T>): Promise<T> {
		for (const p of paths) this.held.add(p);
		try {
			return await fn();
		} finally {
			for (const p of paths) this.held.delete(p);
		}
	}

	/** Inhalt einer neuen Datei unter einer eben gewürfelten Kennung hochladen (siehe `DocManager.seed`). */
	seedNew(docId: string, kind: "md" | "ink", content: string): Promise<void> {
		return this.docs.seed(docId, (doc) => {
			if (kind === "md") {
				if (content) doc.transact(() => doc.getText("content").insert(0, content), LOCAL);
				return content;
			}
			try {
				applyInkFile(doc, content, undefined, LOCAL);
				return content;
			} catch (e) {
				console.warn("[tandem] .ink nicht lesbar, wird nicht übernommen", e);
				return undefined;
			}
		});
	}

	/**
	 * Datei ⇄ Doc abgleichen (md/ink). `true`: Datei und Doc stimmen überein; `false`: unvollständig (Server nicht erreicht,
	 * Datei nicht les- oder schreibbar), später erneut; `null`: nichts zu tun (kein Eintrag, Namenskonflikt, der Inhalt ist
	 * noch gar nicht auf dem Server).
	 */
	async reconcile(docId: string): Promise<boolean | null> {
		let ok: boolean | null = false;
		await this.run(docId, async () => {
			this.fileErrors.delete(docId);
			this.contentMissing.delete(docId);
			ok = await this.doReconcile(docId);
		});
		return ok;
	}

	/** docIds, deren letzter Abgleich an der Datei scheiterte (gesperrt, Name hier nicht erlaubt …). */
	readonly fileErrors = new Set<string>();
	/** docIds, die eingetragen sind, deren Inhalt das anlegende Gerät aber noch nicht hochgeladen hat. */
	readonly contentMissing = new Set<string>();

	/** Pfade, an denen gerade eben hier eine neue Datei entstand (nicht: beim Start vorgefunden). */
	readonly justCreated = new Map<string, { at: number; emptyUntil?: number }>();

	private async doReconcile(docId: string): Promise<boolean | null> {
		let ok: boolean | null = true;
		const entry = this.index.get(docId);
		if (!entry || entry.del || entry.kind === "blob") return null;
		// Namenskonflikt noch offen: Die Datei am Pfad gehört evtl. dem anderen Eintrag → erst auflösen lassen.
		if (this.index.contested(entry.path) || this.held.has(entry.path)) return null;
		const file = this.app.vault.getFileByPath(entry.path);
		// Offene Notiz: der Editor synchronisiert selbst (außer die Datei fehlt – dann neu anlegen).
		if (file && this.hooks.isBound(entry.path)) return true;
		/** Vermerk, falls Datei und Eintrag unabhängig voneinander entstanden. Immer frisch: Die Datei kann währenddessen entstehen. */
		const independent = () => {
			const c = this.justCreated.get(entry.path);
			if (!c || entry.origin === this.hooks.origin() || Date.now() >= (c.emptyUntil ?? Infinity)) return undefined;
			return (this.hooks.arrivedWith?.(docId, c.at) ?? true) ? c : undefined;
		};
		/** Hier leer angelegt und noch nicht gefüllt. */
		let empty = false;
		/** Vermerk beim Zusammenführen: Ein neuerer gilt dem nächsten Abgleich. */
		let seen: { at: number; emptyUntil?: number } | undefined;
		const work = async (s: DocSession, l: { readonly base?: string; setBase(b: string): void }) => {
			ok = s.synced;
			// Während des Wartens auf den Server umbenannt oder gelöscht: nicht unter dem alten Pfad neu anlegen.
			const now = this.index.get(docId);
			if (!now || now.del) return void (ok = null);
			if (now.path !== entry.path) {
				ok = null;
				this.hooks.queueReconcile?.(docId);
				return;
			}
			// Vorab lesen nur, wo es gebraucht wird; zusammengeführt wird unten auf dem dann aktuellen Inhalt.
			const blank = isBlank(s.doc);
			const file = l.base === undefined || blank || this.hooks.readOnly() ? this.app.vault.getFileByPath(entry.path) : null;
			const disk = file ? await this.app.vault.read(file) : null;
			const foreign = entry.origin !== this.hooks.origin();
			if (blank && entry.kind === "md" && (disk || !file)) {
				// Das Doc ist hier nicht leer, sondern unbekannt: Weder die Datei leeren oder leer anlegen noch koppeln, und
				// die eigene Datei nicht einfügen (doppelter Text, sobald der Inhalt kommt).
				const known = disk !== null && (l.base === disk || (!!entry.hash && (await sha256Hex(disk)) === entry.hash));
				// Ist unsere Datei genau der eingetragene Stand, ist sie die Grundlage für alles, was bis dahin getippt wird.
				if (known && foreign) l.setBase(disk);
				if (!s.synced && (foreign || l.base)) return;
				// Eingetragen, aber vom anderen Gerät noch nicht hochgeladen. Dessen Upload meldet der Server.
				if (s.synced && foreign && entry.hash && entry.hash !== EMPTY_HASH && (!file || l.base !== undefined || this.hooks.readOnly())) {
					this.contentMissing.add(docId);
					return void (ok = null);
				}
			}
			if (this.hooks.readOnly()) {
				const final = entry.kind === "ink" ? encodeInkDoc(s.doc) : s.doc.getText("content").toString();
				if (final === null || (!s.synced && final === "")) return;
				if (disk !== final) await this.write(entry.path, final);
				l.setBase(final);
				return;
			}
			// Nur für den Erstimport-Vergleich; sonst gilt beim Zusammenführen die dann aktuelle Grundlage.
			let imported: string | undefined;
			if (l.base === undefined && disk !== null && entry.origin && foreign && entry.hash) {
				// Erstimport von einem anderen Gerät: Ist unsere Datei genau der importierte Stand,
				// ist sie schon „synchron“ – nicht noch einmal einfügen (sonst doppelter Inhalt).
				if ((await sha256Hex(disk)) === entry.hash) {
					const cur = entry.kind === "ink" ? encodeInkDoc(s.doc) : s.doc.getText("content").toString();
					if (!cur) {
						l.setBase(disk);
						return;
					}
					imported = disk;
				}
			}
			let own: ReturnType<typeof independent>;
			const merge = (d: string | null, base = l.base ?? imported) => (entry.kind === "ink" ? this.mergeInk(s.doc, d, base) : this.mergeText(s.doc, d, base, own !== undefined && (base === undefined || own.emptyUntil !== undefined)));
			const f = this.app.vault.getFileByPath(entry.path);
			if (!f) {
				const final = merge(null);
				if (final === null) return;
				await this.write(entry.path, final);
				l.setBase(final);
				return;
			}
			// Lesen, zusammenführen und schreiben in EINEM Schritt auf dem aktuellen Dateiinhalt:
			// Hat Ink Blocks/Claude Code/… die Datei seit dem Lesen oben geändert, wird diese Fassung
			// zusammengeführt statt blind überschrieben (sonst gingen Striche/Radierungen verloren).
			let final: string | null = null;
			let current: string | null = null;
			const rmw = () =>
				this.app.vault.process(f, (data) => {
					// Datei inzwischen umbenannt bzw. wird gerade weggeräumt: nicht fremden Inhalt zusammenführen
					if (f.path !== entry.path || this.held.has(entry.path) || this.index.get(docId)?.del || this.app.vault.getFileByPath(entry.path) !== f) {
						ok = null;
						return data;
					}
					// Seit dem Start dieses Abgleichs geöffnet: Der Editor hat die Änderungen schon. Schriebe Tandem sie hier
					// noch in die Datei, führte Obsidian sie ein zweites Mal in den Editor zusammen (doppelter Text).
					if (this.hooks.isBound(entry.path)) return data;
					current = data;
					const known = !isBlank(s.doc);
					// Leer angelegt, oder die Vorlage ist noch nicht da und nur Tandem hat inzwischen geschrieben.
					seen = this.justCreated.get(entry.path);
					own = independent();
					empty = data === "" || (own?.emptyUntil !== undefined && data === l.base);
					final = merge(data);
					// Letzte Sicherung: Ein Doc ohne Vorgeschichte darf keine Datei leeren.
					if (final === "" && data !== "" && !known) {
						final = null;
						ok = null;
						return data;
					}
					if (entry.kind === "md" && this.hooks.isOpening?.(entry.path)) {
						final = data;
						return data;
					}
					if (final === null || final === data) return data;
					this.mark(`w:${entry.path}`, final);
					return final;
				});
			// vault.process ist nicht atomar gegenüber gleichzeitigem Speichern durch Ink Blocks → dessen Warteschlange nutzen
			if (entry.kind === "ink" && this.hooks.exclusive) await this.hooks.exclusive(entry.path, rmw);
			else await rmw();
			if (final === null) return;
			l.setBase(final);
			if (entry.kind === "ink" && current !== final) this.hooks.onInkWritten?.(entry.path);
		};
		const guarded: typeof work = async (s, l) => {
			try {
				await work(s, l);
			} catch (e) {
				this.fileErrors.add(docId);
				throw e;
			}
		};
		await this.docs.withDoc(docId, guarded, undefined, {
			reconciles: true,
			// Jemand öffnet die Notiz: nicht länger als nötig warten lassen.
			giveUp: () => !!this.hooks.isOpening?.(entry.path),
		});
		if (ok && seen && this.justCreated.get(entry.path) === seen) {
			if (empty && independent()) seen.emptyUntil ??= Date.now() + TEMPLATE_WAIT;
			else this.justCreated.delete(entry.path);
		}
		return ok;
	}

	/** `independent`: Datei und Doc entstanden unabhängig voneinander, keines ist eine ältere Fassung des anderen. */
	private mergeText(doc: Y.Doc, disk: string | null, base: string | undefined, independent = false): string {
		const ytext = doc.getText("content");
		const cur = ytext.toString();
		if (disk !== null && disk !== base && disk !== cur) {
			// Eine leere Datei ohne Grundlage belegt kein Löschen.
			if (base === undefined && disk === "") return cur;
			// Auf zwei Geräten gleichzeitig angelegt: beides behalten, Gemeinsames einmal. Nicht bei vorgefundenen Dateien, dort
			// kämen veraltete Zeilen zurück.
			if (independent && disk !== "" && cur !== "") base = "";
			if (base === undefined) {
				// Gerät kennt die Datei noch nicht: leeres Doc → Datei hochladen, sonst Datei als Diff gegen den Server.
				if (cur === "") doc.transact(() => ytext.insert(0, disk), LOCAL);
				else applyTextDiff(ytext, cur, disk, LOCAL);
			} else {
				const edits = rebaseEdits(base, disk, cur);
				doc.transact(() => {
					for (const e of edits) {
						if (e.to > e.from) ytext.delete(e.from, e.to - e.from);
						if (e.insert) ytext.insert(e.from, e.insert);
					}
				}, LOCAL);
			}
		}
		return ytext.toString();
	}

	private mergeInk(doc: Y.Doc, disk: string | null, base: string | undefined): string | null {
		if (disk !== null && disk !== base) {
			try {
				applyInkFile(doc, disk, base, LOCAL);
			} catch (e) {
				console.warn("[tandem] .ink nicht lesbar, wird nicht übernommen", e);
			}
		}
		return encodeInkDoc(doc);
	}

	/** Datei mit Inhalt schreiben (anlegen inkl. Ordner). */
	async write(path: string, content: string) {
		path = normalizePath(path);
		this.mark(`w:${path}`, content);
		await this.writes(path, async () => {
			const f = this.app.vault.getFileByPath(path);
			if (f) await this.app.vault.process(f, () => content);
			else {
				await this.ensureFolder(path);
				await this.app.vault.create(path, content);
			}
		});
	}

	/** Pfade, unter denen Tandem gerade schreibt. */
	private writing = new Map<string, number>();

	/** Schreibt unter `path`; wird gerade ein Ordner darüber weggeräumt, erst danach (sonst wanderte die Datei mit). */
	private async writes<T>(path: string, fn: () => Promise<T>): Promise<T> {
		for (let t; (t = this.trashing.find((t) => t.running && path.startsWith(t.dir + "/"))); ) await t.done;
		this.writing.set(path, (this.writing.get(path) ?? 0) + 1);
		try {
			return await fn();
		} finally {
			const n = this.writing.get(path)! - 1;
			if (n) this.writing.set(path, n);
			else this.writing.delete(path);
		}
	}

	/** Ordner, die gerade als Ganzes in den Papierkorb gehen oder kürzlich gingen (Ereignisse können nachkommen). */
	private trashing: { dir: string; own: Set<string>; running: boolean; until: number; done: Promise<void> }[] = [];

	/** Gehört das Löschen von `path` zu einem Ordner, den Tandem wegräumt? */
	private ownFolderDelete(path: string): boolean {
		this.trashing = this.trashing.filter((t) => t.running || t.until > Date.now());
		for (const t of this.trashing) {
			// Danach nur noch, was dazugehörte, und jedes einmal: Sonst verschluckte es ein echtes Löschen der Person.
			if (!t.running) {
				if (t.own.delete(path)) return true;
			} else if (path === t.dir || path.startsWith(t.dir + "/")) {
				t.own.delete(path);
				return true;
			}
		}
		return false;
	}

	async writeBinary(path: string, data: ArrayBuffer) {
		path = normalizePath(path);
		this.mark(`w:${path}`);
		await this.writes(path, async () => {
			const f = this.app.vault.getFileByPath(path);
			if (f) await this.app.vault.modifyBinary(f, data);
			else {
				await this.ensureFolder(path);
				await this.app.vault.createBinary(path, data);
			}
		});
	}

	async rename(from: string, to: string) {
		const f = this.app.vault.getAbstractFileByPath(from);
		if (!f || this.app.vault.getAbstractFileByPath(to)) return;
		await this.writes(to, async () => {
			this.mark(`r:${from}\u0000${to}`);
			await this.ensureFolder(to);
			await this.app.vault.rename(f, to);
		});
		await this.pruneEmpty(from);
	}

	async trash(path: string) {
		const f = this.app.vault.getAbstractFileByPath(path);
		if (!f) return;
		// Der Papierkorb des Systems kann dauern: Marke bis zum Ende halten, danach nur kurz (ein späteres Löschen ist echt).
		this.mark(`d:${path}`, null, 600_000);
		let ok = false;
		try {
			// Typ sagt Promise<void>, zur Laufzeit liefert Obsidian ein boolean (false = Papierkorb nicht verfügbar).
			ok = (await this.app.fileManager.trashFile(f)) as unknown as boolean;
		} catch {
			ok = false;
		}
		if (!ok && this.app.vault.getAbstractFileByPath(path)) {
			// Kein System-Papierkorb (z. B. headless) oder Papierkorb hat abgelehnt: endgültig löschen.
			try {
				await (f instanceof TFolder ? this.app.vault.delete(f, true) : this.app.vault.delete(f));
			} catch (e) {
				// Datei ist noch da: Löscht die Person sie jetzt selbst, ist das echt.
				this.own.delete(`d:${path}`);
				throw e;
			}
		}
		if (this.own.has(`d:${path}`)) this.mark(`d:${path}`);
		await this.pruneEmpty(path);
	}

	/**
	 * Mehrere anderswo gelöschte Dateien wegräumen. Wurde ein Ordner vollständig gelöscht, wandert er als Ganzes in den
	 * Papierkorb: ein Vorgang statt Tausender (Obsidian blockiert dabei jedes Mal die Oberfläche), und er lässt sich
	 * dort als Ganzes wiederherstellen.
	 */
	async trashAll(paths: string[]) {
		const gone = new Set(paths);
		const covered = new Map<TFolder, boolean>();
		/** Alles darin (auch in Unterordnern) gehört zu den gelöschten Dateien. */
		const isCovered = (dir: TFolder): boolean => {
			let ok = covered.get(dir);
			if (ok === undefined) covered.set(dir, (ok = dir.children.length > 0 && dir.children.every((c) => (c instanceof TFolder ? isCovered(c) : gone.has(c.path)))));
			return ok;
		};
		const dirs = new Set<TFolder>();
		for (const p of paths) {
			let top: TFolder | null = null;
			for (let d = this.app.vault.getFileByPath(p)?.parent ?? null; d && !d.isRoot() && isCovered(d); d = d.parent) top = d;
			if (top) dirs.add(top);
		}
		for (const dir of dirs) {
			const files = filesIn(dir);
			// Ein einzelner Vorgang lohnt erst ab mehreren Dateien; Verstecktes kennt nur die Platte, es darf nicht mitgehen.
			if (files.length < 2 || (await this.hasHidden(dir))) continue;
			// Inzwischen kam etwas dazu oder ist gerade im Entstehen: dann doch einzeln.
			covered.clear();
			if (!isCovered(dir) || [...this.writing.keys()].some((p) => p.startsWith(dir.path + "/"))) continue;
			// Scheitert es, bleibt der Weg einzeln.
			await this.trashFolder(dir).catch((e) => console.warn("[tandem] Ordner löschen", dir.path, e));
		}
		for (const p of paths) {
			// Eine gesperrte Datei hält die übrigen nicht auf; der nächste Scan versucht sie erneut.
			if (this.app.vault.getAbstractFileByPath(p)) await this.trash(p).catch((e) => console.warn("[tandem] Löschen", p, e));
		}
	}

	/** Ohne Unterbrechung nach der Prüfung aufrufen: Ab hier wartet jedes Schreiben unter dem Ordner. */
	private async trashFolder(dir: TFolder) {
		const prefix = dir.path + "/";
		let finish!: () => void;
		const t = { dir: dir.path, own: new Set(pathsIn(dir)), running: true, until: 0, done: new Promise<void>((ok) => (finish = ok)) };
		this.trashing.push(t);
		try {
			await this.trash(dir.path);
			t.until = Date.now() + 30_000;
		} finally {
			t.running = false;
			finish();
		}
		// Was währenddessen dazukam, ist mit im Papierkorb, sollte aber nicht gelöscht werden.
		for (const [id, e] of this.index.live()) if (e.path.startsWith(prefix) && !this.app.vault.getFileByPath(e.path)) this.hooks.restore?.(id);
	}

	private async hasHidden(dir: TFolder): Promise<boolean> {
		try {
			const l = await this.app.vault.adapter.list(dir.path);
			if (l.files.length + l.folders.length !== dir.children.length) return true;
			for (const c of dir.children) if (c instanceof TFolder && (await this.hasHidden(c))) return true;
			return false;
		} catch {
			return true;
		}
	}

	/** Leere Ordner entfernen, die nach einem Umbenennen/Löschen von anderswo zurückbleiben. */
	private async pruneEmpty(path: string) {
		let dir = path.split("/").slice(0, -1).join("/");
		while (dir) {
			const folder = this.app.vault.getFolderByPath(dir);
			if (!folder || folder.children.length) return;
			this.mark(`d:${dir}`);
			try {
				await this.app.vault.delete(folder);
			} catch {
				return;
			}
			dir = dir.split("/").slice(0, -1).join("/");
		}
	}

	private async ensureFolder(path: string) {
		const dir = path.split("/").slice(0, -1).join("/");
		if (dir && !this.app.vault.getFolderByPath(dir)) {
			try {
				await this.app.vault.createFolder(dir);
			} catch {
				/* existiert schon (Rennen) */
			}
		}
	}

	/** Einträge des Index auf die Platte bringen: neue Dateien anlegen, Umbenennungen, Löschungen. */
	async materialize(docId: string, entry: IndexEntry, prev: IndexEntry | undefined) {
		const vault = this.app.vault;
		if (entry.del) {
			// Lokalen Zustand behalten: wird die Löschung zurückgenommen, ist nichts verloren.
			if (prev && !prev.del && vault.getAbstractFileByPath(prev.path)) await this.trash(prev.path);
			return;
		}
		// Nur mitziehen, wenn die Datei am alten Pfad noch zu DIESEM Eintrag gehört
		// (bei Namenskonflikten gehört der alte Pfad dem Gewinner).
		const owner = prev ? this.index.idForPath(prev.path) : undefined;
		if (prev && !prev.del && prev.path !== entry.path && (!owner || owner === docId) && vault.getAbstractFileByPath(prev.path)) {
			await this.rename(prev.path, entry.path);
		}
		if (entry.kind !== "blob" && (!prev || prev.del || !vault.getFileByPath(entry.path))) {
			if (this.hooks.queueReconcile) this.hooks.queueReconcile(docId);
			else await this.reconcile(docId);
		}
	}

	static isSyncable(file: TFile, ignore: RegExp[]): boolean {
		if (ignore.some((r) => r.test(file.path))) return false;
		return !!kindForPath(file.path);
	}
}
