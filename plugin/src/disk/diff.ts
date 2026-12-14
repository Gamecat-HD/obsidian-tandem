import diff from "fast-diff";
import type * as Y from "yjs";

/**
 * Schneller Diff: für kurze Texte direkt `fast-diff`, für größere mehrzeilige Texte zuerst
 * zeilenweise (vermeidet O(N·D)-Zeichendiff über das ganze Dokument) und nur auf geänderten
 * Blöcken zeichengenau verfeinert.
 */
export function smartDiff(a: string, b: string): diff.Diff[] {
	if (a === b) return a ? [[diff.EQUAL, a]] : [];
	if (a.length + b.length < 4096) return diff(a, b);
	const nlA = a.indexOf("\n");
	const nlB = b.indexOf("\n");
	if (nlA === -1 || nlB === -1) return diff(a, b);

	const lineIds = new Map<string, number>();
	const lines: string[] = [];
	const encode = (s: string): string | null => {
		const codes: number[] = [];
		let start = 0;
		for (;;) {
			const nl = s.indexOf("\n", start);
			const end = nl === -1 ? s.length : nl + 1;
			const line = s.slice(start, end);
			let id = lineIds.get(line);
			if (id === undefined) {
				id = lines.length;
				if (id > 0xffff) return null;
				lineIds.set(line, id);
				lines.push(line);
			}
			codes.push(id);
			if (nl === -1 || end === s.length) break;
			start = end;
		}
		// Stückweise in String umwandeln (Argumentlimit von String.fromCharCode)
		let out = "";
		for (let i = 0; i < codes.length; i += 0x8000) out += String.fromCharCode(...codes.slice(i, i + 0x8000));
		return out;
	};
	const ca = encode(a);
	const cb = encode(b);
	if (ca === null || cb === null) return diff(a, b);

	const decode = (toks: string) => {
		const parts: string[] = new Array(toks.length);
		for (let i = 0; i < toks.length; i++) parts[i] = lines[toks.charCodeAt(i)];
		return parts.join("");
	};

	const raw = diff(ca, cb);
	const out: diff.Diff[] = [];
	const push = (op: -1 | 0 | 1, s: string) => {
		if (!s) return;
		const last = out[out.length - 1];
		if (last && last[0] === op) last[1] += s;
		else out.push([op, s]);
	};
	for (let i = 0; i < raw.length; i++) {
		const [op, toks] = raw[i];
		if (op === diff.EQUAL) {
			push(diff.EQUAL, decode(toks));
			continue;
		}
		// Direkt aufeinanderfolgendes Löschen + Einfügen zeichengenau verfeinern (erhält feine Edits/Cursor).
		let del = "";
		let ins = "";
		while (i < raw.length && raw[i][0] !== diff.EQUAL) {
			if (raw[i][0] === diff.DELETE) del += decode(raw[i][1]);
			else ins += decode(raw[i][1]);
			i++;
		}
		i--;
		if (del && ins && del.length + ins.length <= 20_000) {
			for (const [cop, cs] of diff(del, ins)) push(cop, cs);
		} else {
			if (del) push(diff.DELETE, del);
			if (ins) push(diff.INSERT, ins);
		}
	}
	return out;
}

/**
 * Überträgt den Unterschied alt → neu als minimale Einfüge-/Löschoperationen in ein Y.Text.
 * So bleiben gleichzeitige Änderungen anderer erhalten (kein Komplett-Ersetzen).
 * Gibt zurück, ob sich etwas geändert hat.
 */
export function applyTextDiff(ytext: Y.Text, from: string, to: string, origin?: unknown): boolean {
	if (from === to) return false;
	const parts = smartDiff(from, to);
	const doc = ytext.doc;
	const run = () => {
		let pos = 0;
		for (const [op, str] of parts) {
			if (op === diff.EQUAL) pos += str.length;
			else if (op === diff.DELETE) ytext.delete(pos, str.length);
			else {
				ytext.insert(pos, str);
				pos += str.length;
			}
		}
	};
	if (doc) doc.transact(run, origin);
	else run();
	return true;
}

/** Gleiche Operationen als CodeMirror-ChangeSpec-Liste (für den Editor). */
export function textChanges(from: string, to: string): { from: number; to: number; insert: string }[] {
	const out: { from: number; to: number; insert: string }[] = [];
	let pos = 0;
	for (const [op, str] of smartDiff(from, to)) {
		if (op === diff.EQUAL) pos += str.length;
		else if (op === diff.DELETE) {
			out.push({ from: pos, to: pos + str.length, insert: "" });
			pos += str.length;
		} else out.push({ from: pos, to: pos, insert: str });
	}
	return out;
}

/**
 * Ersetzung `old` → `neu` als Folge kleiner Schritte (Positionen relativ zum Anfang, nacheinander anzuwenden),
 * wenn beide Texte überwiegend gleich sind. Sonst `null` (dann bleibt es beim einfachen Ersetzen,
 * z. B. beim Überschreiben einer Markierung mit ganz anderem Text).
 */
export function minimalReplace(old: string, neu: string): { from: number; to: number; insert: string }[] | null {
	if (old === neu) return [];
	if (old.length + neu.length > 1_000_000) return null; // Diff zu teuer; einfach ersetzen
	const parts = smartDiff(old, neu);
	let same = 0;
	for (const [op, s] of parts) if (op === diff.EQUAL) same += s.length;
	if (same * 2 < Math.max(old.length, neu.length)) return null;
	const out: { from: number; to: number; insert: string }[] = [];
	let pos = 0;
	for (const [op, s] of parts) {
		if (op === diff.EQUAL) pos += s.length;
		else if (op === diff.DELETE) out.push({ from: pos, to: pos + s.length, insert: "" });
		else {
			out.push({ from: pos, to: pos, insert: s });
			pos += s.length;
		}
	}
	return out;
}

const te = new TextEncoder();
const HEX = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, "0"));

export async function sha256Hex(data: ArrayBuffer | Uint8Array | string): Promise<string> {
	const bytes = typeof data === "string" ? te.encode(data) : data instanceof Uint8Array ? data : new Uint8Array(data);
	const h = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes as BufferSource));
	let out = "";
	for (let i = 0; i < h.length; i++) out += HEX[h[i]];
	return out;
}
