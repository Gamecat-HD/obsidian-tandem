import diff from "fast-diff";
import { smartDiff } from "./diff";

export interface Edit {
	from: number;
	to: number;
	insert: string;
}

/** Bearbeitungen, die `base` in `target` überführen (Positionen in `base`). */
export function editsBetween(base: string, target: string): Edit[] {
	const out: Edit[] = [];
	let pos = 0;
	for (const [op, str] of smartDiff(base, target)) {
		if (op === diff.EQUAL) pos += str.length;
		else if (op === diff.DELETE) {
			const last = out.at(-1);
			if (last && last.to === pos && last.from === pos && last.insert) last.to = pos + str.length;
			else out.push({ from: pos, to: pos + str.length, insert: "" });
			pos += str.length;
		} else {
			const last = out.at(-1);
			if (last && last.to === pos) last.insert += str;
			else out.push({ from: pos, to: pos, insert: str });
		}
	}
	return out;
}

/**
 * Bildet aufsteigende Positionen in `base` in einem linearen Durchlauf auf `other` ab
 * (beide Texte stammen von `base` ab; bei Einfügungen in `other` genau an der Stelle davor bleiben).
 */
function monotonicMapper(base: string, other: string) {
	const parts = smartDiff(base, other);
	let idx = 0;
	let b = 0;
	let o = 0;
	return (p: number): number => {
		while (idx < parts.length) {
			const [op, str] = parts[idx];
			const len = str.length;
			if (op === diff.EQUAL) {
				if (p <= b + len) return o + (p - b);
				b += len;
				o += len;
			} else if (op === diff.DELETE) {
				if (p < b + len) return o; // Bereich in `other` gelöscht → auf den Anfang kollabieren
				b += len;
			} else {
				if (p === b) return o;
				o += len;
			}
			idx++;
		}
		return o + (p - b);
	};
}

/**
 * 3-Wege-Zusammenführung: Die Änderungen base → `mine` werden auf `theirs` übertragen.
 * Beide Seiten bleiben erhalten; überlappen Löschungen, wird nur gelöscht, was in `theirs` noch existiert.
 * Liefert die Bearbeitungen relativ zu `theirs` (absteigend sortiert, direkt anwendbar).
 */
export function rebaseEdits(base: string, mine: string, theirs: string): Edit[] {
	const map = monotonicMapper(base, theirs);
	const edits = editsBetween(base, mine).map((e) => {
		const from = map(e.from);
		const to = Math.max(from, map(e.to));
		return { from, to, insert: e.insert };
	});
	return edits.sort((a, b) => b.from - a.from || b.to - a.to);
}

export function applyEdits(text: string, edits: Edit[]): string {
	if (!edits.length) return text;
	// Standardfall (absteigend, nicht überlappend): in einem Durchlauf ohne O(E·N)-Stringkopien.
	const chunks: string[] = [];
	let cur = 0;
	let ok = true;
	for (let i = edits.length - 1; i >= 0; i--) {
		const e = edits[i];
		if (e.from < cur || e.to < e.from) {
			ok = false;
			break;
		}
		if (e.from > cur) chunks.push(text.slice(cur, e.from));
		if (e.insert) chunks.push(e.insert);
		cur = e.to;
	}
	if (ok) {
		if (cur < text.length) chunks.push(text.slice(cur));
		return chunks.join("");
	}
	let out = text;
	for (const e of edits) out = out.slice(0, e.from) + e.insert + out.slice(e.to);
	return out;
}

/** 3-Wege-Merge als Text. */
export function merge3(base: string, mine: string, theirs: string): string {
	if (mine === base) return theirs;
	if (theirs === base) return mine;
	if (mine === theirs) return mine;
	return applyEdits(theirs, rebaseEdits(base, mine, theirs));
}
