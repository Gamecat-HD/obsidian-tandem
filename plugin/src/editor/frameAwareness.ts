/**
 * Awareness für den Editor, die Änderungen anderer höchstens einmal je Bild meldet.
 *
 * yRemoteSelections löst bei jeder Meldung eine komplette Editor-Aktualisierung aus (alle Erweiterungen, auch die von
 * Obsidian). Jede Taste eines anderen bringt Text und Cursor als zwei Nachrichten, bei vielen Personen kommen Dutzende
 * Meldungen je Bild an – sichtbar wäre davon ohnehin nur die letzte. Zustände werden immer sofort gelesen und
 * gesendet, nur das `change`-Ereignis wartet auf das nächste Bild. Der Text selbst ist davon nicht betroffen.
 */
import type { Awareness } from "y-protocols/awareness";

type Change = { added: number[]; updated: number[]; removed: number[] };
type Listener = (c: Change, origin: unknown) => void;

export function frameAwareness(awareness: Awareness, win: () => Pick<Window, "requestAnimationFrame" | "cancelAnimationFrame">): Awareness {
	const wrapped = new Map<unknown, { fn: Listener; cancel: () => void }>();
	// Alles außer `on`/`off` für `change` geht unverändert an die echte Awareness (gemeinsame Zustände und Methoden).
	const view = Object.create(awareness) as Awareness;
	view.on = ((name: string, fn: Listener) => {
		if (name !== "change") return awareness.on(name as "change", fn);
		let waiting: Record<keyof Change, Set<number>> | null = null;
		let frame: { win: Pick<Window, "cancelAnimationFrame">; id: number } | null = null;
		let lastOrigin: unknown;
		const collect: Listener = (c, origin) => {
			waiting ??= { added: new Set(), updated: new Set(), removed: new Set() };
			for (const k of ["added", "updated", "removed"] as const) for (const id of c[k]) waiting[k].add(id);
			lastOrigin = origin;
			if (frame) return;
			const w = win();
			frame = {
				win: w,
				id: w.requestAnimationFrame(() => {
					frame = null;
					const all = waiting!;
					waiting = null;
					fn({ added: [...all.added], updated: [...all.updated], removed: [...all.removed] }, lastOrigin);
				}),
			};
		};
		wrapped.set(fn, {
			fn: collect,
			cancel: () => {
				frame?.win.cancelAnimationFrame(frame.id);
				frame = null;
			},
		});
		awareness.on("change", collect);
	}) as Awareness["on"];
	view.off = ((name: string, fn: Listener) => {
		const w = name === "change" ? wrapped.get(fn) : undefined;
		if (!w) return awareness.off(name as "change", fn);
		wrapped.delete(fn);
		w.cancel();
		awareness.off("change", w.fn);
	}) as Awareness["off"];
	return view;
}
