/**
 * Sucht alle offenen Markdown-Editoren und koppelt sie an das Doc ihrer Datei.
 * Wechselt ein Tab die Datei, wird entkoppelt und neu gekoppelt.
 */
import { MarkdownView, type App, type TFile } from "obsidian";
import type { EditorView } from "@codemirror/view";
import type { DocManager } from "../docs/DocManager";
import { isBlank, type DocSession } from "../docs/DocSession";
import { rebaseEdits } from "../disk/rebase";
import { bindEditor, filePathOf, unbindEditor } from "./collab";

/** Obsidian stellt den CM6-EditorView als `cm` bereit (nicht offiziell typisiert). */
const cmOf = (view: MarkdownView) => (view.editor as unknown as { cm?: EditorView } | undefined)?.cm;

/** Dateistand, von dem die Ansicht ausgeht (intern; fehlt er, `undefined`). */
function lastSaved(view: MarkdownView): string | undefined {
	const t = (view as unknown as { lastSavedData?: unknown }).lastSavedData;
	return typeof t === "string" ? t : undefined;
}

interface Binding {
	path: string;
	docId: string;
	session: DocSession;
}

/** `tries`: abgelehnte Versuche, `retries`: davon durch einen geglückten Abgleich vorgezogene. */
interface Unready {
	tries: number;
	retries: number;
	timer: number;
	due: number;
}

export interface BinderDeps {
	app: App;
	docs: DocManager;
	docIdFor(file: TFile): string | undefined;
	/** Vor dem Koppeln: Datei → Doc (offline entstandene Änderungen übernehmen). Ergebnis wie `DiskBridge.reconcile`. */
	prepare(docId: string): Promise<boolean | null>;
	/** Vorbereitet, aber doch nicht gekoppelt (Tab gewechselt): Datei noch auf den Stand des Docs bringen. */
	abandoned(docId: string): void;
	localUser(): { id: string; name: string; color: string };
	readOnly(): boolean;
	onBound?(path: string, docId: string, session: DocSession): void;
	onUnbound?(path: string, docId: string): void;
}

export class EditorBinder {
	private bound = new Map<EditorView, Binding>();
	private pending = new Map<EditorView, string>();
	private boundPaths = new Map<string, number>();
	/** Noch nicht koppelbare Notizen (docId → nächster Versuch): Der Editor zeigt solange einfach die Datei. */
	private unready = new Map<string, Unready>();

	constructor(private d: BinderDeps) {}

	isBound(path: string) {
		return (this.boundPaths.get(path) ?? 0) > 0;
	}

	/** Wird gerade gekoppelt. */
	isOpening(path: string) {
		for (const p of this.pending.values()) if (p === path) return true;
		return false;
	}

	/** Inhalt, den Obsidian zuletzt aus einem gekoppelten Editor dieser Datei gespeichert (bzw. geladen) hat. */
	savedText(path: string): string | undefined {
		for (const leaf of this.d.app.workspace.getLeavesOfType("markdown")) {
			const view = leaf.view;
			if (!(view instanceof MarkdownView) || view.file?.path !== path) continue;
			const cm = cmOf(view);
			if (cm && this.bound.get(cm)?.path === path) return lastSaved(view);
		}
		return undefined;
	}

	sessionFor(path: string): DocSession | undefined {
		for (const b of this.bound.values()) if (b.path === path) return b.session;
		return undefined;
	}

	views(): { view: EditorView; path: string; session: DocSession }[] {
		return [...this.bound].map(([view, b]) => ({ view, path: b.path, session: b.session }));
	}

	/** Bei jedem Layout-/Dateiwechsel aufrufen. */
	refresh() {
		const seen = new Set<EditorView>();
		for (const leaf of this.d.app.workspace.getLeavesOfType("markdown")) {
			const view = leaf.view;
			if (!(view instanceof MarkdownView) || !view.file) continue;
			const cm = cmOf(view);
			if (!cm) continue;
			seen.add(cm);
			const file = view.file;
			// Gelöschte Datei, Tab zeigt sie noch: entkoppeln.
			const docId = this.d.app.vault.getFileByPath(file.path) ? this.d.docIdFor(file) : undefined;
			const b = this.bound.get(cm);
			if (b && (b.path !== file.path || b.docId !== docId)) this.unbind(cm);
			if (!docId || this.bound.has(cm) || this.pending.get(cm) === file.path) continue;
			void this.bind(view, cm, file, docId);
		}
		for (const cm of [...this.bound.keys()]) if (!seen.has(cm)) this.unbind(cm);
	}

	private async bind(view: MarkdownView, cm: EditorView, file: TFile, docId: string) {
		// Beim Umbenennen ändert Obsidian den Pfad an `file` selbst.
		const path = file.path;
		this.pending.set(cm, path);
		let bound = false;
		let moved = false;
		try {
			const ready = await this.d.prepare(docId);
			const session = await this.d.docs.acquire(docId, { awareness: true });
			// Inzwischen eine andere Datei im Tab, oder schon gekoppelt?
			if (this.pending.get(cm) !== path || filePathOf(cm.state) !== path || file.path !== path || this.bound.has(cm)) {
				this.d.docs.release(docId);
				if (this.pending.get(cm) === path && !this.bound.has(cm)) {
					// Pfad geändert: gleich neu koppeln. Sonst hängt nur die Ansicht noch nach: später.
					if (file.path !== path || view.file?.path !== path) moved = true;
					else this.later(docId);
				}
				return;
			}
			const u = this.d.localUser();
			session.awareness!.setLocalStateField("user", { id: u.id, name: u.name, color: u.color, colorLight: u.color + "33" });
			const ytext = session.doc.getText("content");
			// Schon vor dem Koppeln getippt? Ins Doc übernehmen, bevor der Editor dessen Stand bekommt.
			const loaded = lastSaved(view);
			const typed = cm.state.doc.toString();
			// Inhalt dieser Notiz hier noch unbekannt (Server hat nicht geantwortet) oder Zuordnung unklar (Namenskonflikt):
			// Koppeln würde den Editor leeren und Obsidian danach die Datei. Getipptes speichert solange Obsidian in die
			// Datei; der Abgleich beim nächsten Versuch übernimmt es von dort.
			if (ready === null || (isBlank(session.doc) && (loaded ?? typed) !== "")) {
				this.d.docs.release(docId);
				this.later(docId);
				return;
			}
			this.settled(docId);
			if (loaded !== undefined && typed !== loaded && typed !== ytext.toString() && !this.d.readOnly()) {
				session.doc.transact(() => {
					for (const e of rebaseEdits(loaded, typed, ytext.toString())) {
						if (e.to > e.from) ytext.delete(e.from, e.to - e.from);
						if (e.insert) ytext.insert(e.from, e.insert);
					}
				});
			}
			bindEditor(cm, path, ytext, session.awareness!, this.d.readOnly());
			bound = true;
			this.bound.set(cm, { path, docId, session });
			this.boundPaths.set(path, (this.boundPaths.get(path) ?? 0) + 1);
			this.d.onBound?.(path, docId, session);
		} catch (e) {
			console.warn("[tandem] Koppeln fehlgeschlagen", path, e);
			this.later(docId);
		} finally {
			if (this.pending.get(cm) === path) this.pending.delete(cm);
			if (!bound && !this.bound.has(cm)) this.d.abandoned(docId);
			if (moved) this.refresh();
		}
	}

	private later(docId: string) {
		const u = this.unready.get(docId) ?? { tries: 0, retries: 0, timer: 0, due: 0 };
		this.wait(docId, u, 1000 * 2 ** u.tries++);
	}

	private wait(docId: string, u: Unready, ms: number) {
		window.clearTimeout(u.timer);
		ms = Math.min(30_000, ms);
		u.due = Date.now() + ms;
		u.timer = window.setTimeout(() => this.refresh(), ms);
		this.unready.set(docId, u);
	}

	private settled(docId: string) {
		const u = this.unready.get(docId);
		if (u) window.clearTimeout(u.timer);
		this.unready.delete(docId);
	}

	/**
	 * Der Abgleich dieser Notiz hat jetzt geklappt: bald koppeln, falls sie offen darauf wartet. Mit wachsender Pause, denn
	 * ein abgelehntes Koppeln stößt selbst einen Abgleich an – ohne sie liefe das im Kreis.
	 */
	retry(docId: string) {
		const u = this.unready.get(docId);
		if (!u) return;
		const ms = 1000 * 2 ** u.retries++;
		if (Date.now() + ms < u.due) this.wait(docId, u, ms);
	}

	private unbind(cm: EditorView) {
		const b = this.bound.get(cm);
		if (!b) return;
		this.bound.delete(cm);
		unbindEditor(cm);
		const n = (this.boundPaths.get(b.path) ?? 1) - 1;
		if (n <= 0) this.boundPaths.delete(b.path);
		else this.boundPaths.set(b.path, n);
		this.d.docs.release(b.docId);
		this.d.onUnbound?.(b.path, b.docId);
	}

	/** Pfad hat sich geändert (Umbenennen): Bindungen nachziehen. */
	renamed(oldPath: string, newPath: string) {
		for (const b of this.bound.values()) if (b.path === oldPath) b.path = newPath;
		const n = this.boundPaths.get(oldPath);
		if (n) {
			this.boundPaths.delete(oldPath);
			this.boundPaths.set(newPath, n);
		}
		// Der Wächter im Sync-Plugin kennt den alten Pfad → neu koppeln.
		for (const [cm, b] of [...this.bound]) if (b.path === newPath) this.unbind(cm);
		this.refresh();
	}

	destroy() {
		for (const id of [...this.unready.keys()]) this.settled(id);
		for (const cm of [...this.bound.keys()]) this.unbind(cm);
	}
}
