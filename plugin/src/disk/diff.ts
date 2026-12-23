import diff from "fast-diff";
import type * as Y from "yjs";

/** Rechenvorrat für Myers (Schritte). Ist er leer, wird gröber verglichen statt länger gerechnet. */
interface Work {
	left: number;
}

type Push = (op: -1 | 0 | 1, s: string) => void;

/** Kleine Blöcke vergleicht `fast-diff` direkt Zeichen für Zeichen (Kosten höchstens alt × neu). */
const SMALL_BLOCK = 4_000_000;
/** Bis zu dieser Größe (alt + neu) wird ein Block ohne Zeilenpaare noch wortweise verglichen. */
const WORD_BLOCK = 300_000;

/**
 * Schneller Diff: für kurze Texte direkt `fast-diff`, für größere zuerst zeilenweise; geänderte Blöcke werden über
 * ähnliche Zeilen, dann Wörter, dann Zeichen verfeinert. So bleibt auch eine neu ausgerichtete große Tabelle eine Folge
 * kleiner Änderungen je Zelle. Die Rechenzeit ist begrenzt: sehr verschiedene Stellen werden am Stück ersetzt.
 */
export function smartDiff(a: string, b: string): diff.Diff[] {
	if (a === b) return a ? [[diff.EQUAL, a]] : [];
	if (a.length + b.length < 4096) return diff(a, b);
	const out: diff.Diff[] = [];
	// Zwischen zwei gleichen Stellen genügt je ein Löschen und ein Einfügen.
	let del = "";
	let ins = "";
	const flush = () => {
		if (del) out.push([diff.DELETE, del]);
		if (ins) out.push([diff.INSERT, ins]);
		del = ins = "";
	};
	const push: Push = (op, s) => {
		if (!s) return;
		if (op === diff.DELETE) del += s;
		else if (op === diff.INSERT) ins += s;
		else if (del || ins || !out.length) flush(), out.push([op, s]);
		else out[out.length - 1][1] += s;
	};
	const work: Work = { left: 4_000_000 };
	const small: Work = { left: 1.5 * SMALL_BLOCK };
	const la = splitLines(a);
	const lb = splitLines(b);
	const id = numbering();
	const same = matchSeq(la.map(id), lb.map(id));
	eachGap(la, lb, same, push, (x, y) => {
		const cost = textLength(x) * textLength(y);
		if (cost <= SMALL_BLOCK && cost <= small.left) {
			small.left -= cost;
			for (const [op, s] of diff(x.join(""), y.join(""))) push(op, s);
		} else refineLines(x, y, push, work);
	});
	flush();
	return out;
}

const splitLines = (s: string): string[] => s.match(/[^\n]*\n|[^\n]+$/g) ?? [];

const textLength = (parts: string[]) => parts.reduce((n, s) => n + s.length, 0);

/** Gleiche Texte bekommen dieselbe Nummer. */
function numbering(): (s: string) => number {
	const ids = new Map<string, number>();
	return (s) => {
		let n = ids.get(s);
		if (n === undefined) ids.set(s, (n = ids.size));
		return n;
	};
}

/**
 * Zuordnung `ab` (aufsteigend, wie von `matchSeq`) der Reihe nach ausgeben: Paare an `pair` (ohne: unverändert), was
 * dazwischen auf beiden Seiten übrig bleibt, an `gap`; einseitige Reste sind reines Löschen oder Einfügen.
 */
function eachGap(a: string[], b: string[], ab: Int32Array, push: Push, gap: (x: string[], y: string[]) => void, pair?: (x: string, y: string) => void) {
	let i = 0;
	let j = 0;
	for (let k = 0; k <= a.length; k++) {
		const end = k === a.length;
		if (!end && ab[k] < 0) continue;
		const to = end ? b.length : ab[k];
		if (i < k && j < to) gap(a.slice(i, k), b.slice(j, to));
		else {
			push(diff.DELETE, a.slice(i, k).join(""));
			push(diff.INSERT, b.slice(j, to).join(""));
		}
		if (end) break;
		if (pair) pair(a[k], b[to]);
		else push(diff.EQUAL, a[k]);
		i = k + 1;
		j = to + 1;
	}
}

/**
 * Block ohne gleiche Zeilen: erst Zeilen paaren, die sich nur in Leerraum und Strichen unterscheiden (neue
 * Spaltenbreite), dann solche mit gleichem Anfang (erste Zelle); der Rest bei gleicher Zahl der Reihe nach, sonst wortweise.
 */
function refineLines(a: string[], b: string[], push: Push, work: Work) {
	const line = (x: string, y: string) => refineLine(x, y, push, work);
	if (a.length === 1 && b.length === 1) return line(a[0], b[0]);
	const byKey = (key: (s: string) => string, x: string[], y: string[], pair: (x: string, y: string) => void, rest: (x: string[], y: string[]) => void) => {
		const id = numbering();
		// Leere Schlüssel (Leerzeilen, Trennstriche) sagen nichts über Ähnlichkeit: nie paaren.
		let none = -1;
		const num = (s: string) => {
			const k = key(s);
			return k ? id(k) : none--;
		};
		eachGap(x, y, matchSeq(x.map(num), y.map(num), 1500, work), push, rest, pair);
	};
	byKey(bare, a, b, (x, y) => refineFill(x, y, push), (x, y) =>
		byKey((s) => bare(s).slice(0, 16), x, y, line, (x, y) => {
			if (x.length === y.length) x.forEach((s, i) => line(s, y[i]));
			else if (textLength(x) + textLength(y) <= WORD_BLOCK) refineWords(x.join(""), y.join(""), push, work);
			else {
				push(diff.DELETE, x.join(""));
				push(diff.INSERT, y.join(""));
			}
		}),
	);
}

/** Füllzeichen, mit denen Tabellen ausgerichtet werden: Leerraum und Striche. */
const FILL = /[ \t\r\n-]+/g;
const isFill = (c: number) => c === 32 || c === 45 || c === 9 || c === 10 || c === 13;
const bare = (s: string) => s.replace(FILL, "");

/** Zwei Zeilen, die sich nur in Füllzeichen unterscheiden (`bare` gleich): in einem Durchgang vergleichen. */
function refineFill(a: string, b: string, push: Push) {
	let i = 0;
	let j = 0;
	while (i < a.length || j < b.length) {
		const [i0, j0] = [i, j];
		while (i < a.length && a.charCodeAt(i) === b.charCodeAt(j)) i++, j++;
		push(diff.EQUAL, a.slice(i0, i));
		const [i1, j1] = [i, j];
		while (i < a.length && a.charCodeAt(i) !== b.charCodeAt(j) && isFill(a.charCodeAt(i))) i++;
		if (i === i1) while (j < b.length && a.charCodeAt(i) !== b.charCodeAt(j) && isFill(b.charCodeAt(j))) j++;
		push(diff.DELETE, a.slice(i1, i));
		push(diff.INSERT, b.slice(j1, j));
	}
}

function refineLine(a: string, b: string, push: Push, work: Work) {
	if (a.length + b.length > 4000) refineWords(a, b, push, work);
	else ifSimilar(a, b, push, (p) => refineChars(a, b, p, work));
}

const inkLength = (s: string) => {
	let n = 0;
	for (let i = 0; i < s.length; i++) if (!isFill(s.charCodeAt(i))) n++;
	return n;
};

/**
 * Ergebnis von `run` nur übernehmen, wenn mindestens ein Viertel des kürzeren Textes gleich geblieben ist (ohne
 * Füllzeichen). Sonst am Stück ersetzen, statt ganz andere Texte an zufällig gleichen Leerzeichen zu verzahnen.
 */
function ifSimilar(a: string, b: string, push: Push, run: (push: Push) => void) {
	const parts: diff.Diff[] = [];
	let same = 0;
	run((op, s) => {
		parts.push([op, s]);
		if (op === diff.EQUAL) same += inkLength(s);
	});
	if (same * 4 < Math.min(inkLength(a), inkLength(b))) {
		push(diff.DELETE, a);
		push(diff.INSERT, b);
	} else for (const [op, s] of parts) push(op, s);
}

function refineWords(a: string, b: string, push: Push, work: Work) {
	const words = (s: string) => s.match(/[\p{L}\p{N}_]+|\s+|[^]/gu) ?? [];
	const x = words(a);
	const y = words(b);
	const id = numbering();
	const ab = matchSeq(x.map(id), y.map(id), 1500, work);
	ifSimilar(a, b, push, (push) => eachGap(x, y, ab, push, (p, q) => refineChars(p.join(""), q.join(""), push, work)));
}

/** Zeichenweise (ganze Codepunkte, nie halbe Ersatzpaare). Kaum Ähnliches wird am Stück ersetzt. */
function refineChars(a: string, b: string, push: Push, work: Work) {
	const high = (c: number) => (c & 0xfc00) === 0xd800;
	let s = 0;
	let xe = a.length;
	let ye = b.length;
	while (s < xe && s < ye && a.charCodeAt(s) === b.charCodeAt(s)) s++;
	if (s && high(a.charCodeAt(s - 1))) s--;
	while (xe > s && ye > s && a.charCodeAt(xe - 1) === b.charCodeAt(ye - 1)) xe--, ye--;
	// Endet das Gleiche mitten in einem Ersatzpaar, gehört die hintere Hälfte noch zum Unterschied.
	if (xe < a.length && (a.charCodeAt(xe) & 0xfc00) === 0xdc00) xe++, ye++;
	push(diff.EQUAL, a.slice(0, s));
	const x = a.slice(s, xe);
	const y = b.slice(s, ye);
	const cap = Math.min(1500, Math.abs(x.length - y.length) + Math.min(x.length, y.length));
	if (x && y && work.left > 0) {
		const p = Array.from(x);
		const q = Array.from(y);
		const code = (c: string) => c.codePointAt(0)!;
		const ab = new Int32Array(p.length).fill(-1);
		for (const [i, j] of myers(p.map(code), q.map(code), cap, work) ?? []) ab[i] = j;
		eachGap(p, q, ab, push, (d, e) => {
			push(diff.DELETE, d.join(""));
			push(diff.INSERT, e.join(""));
		});
	} else {
		push(diff.DELETE, x);
		push(diff.INSERT, y);
	}
	push(diff.EQUAL, a.slice(xe));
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

/**
 * Längste gemeinsame Teilfolge zweier Zahlenfolgen (Zeilen oder Wörter als Nummern). Liefert je Element von `a` den
 * Index in `b` oder -1. Mehr als `cap` Unterschiede (oder Vorrat `work` leer): schnelle Näherung statt quadratischer Laufzeit.
 */
export function matchSeq(a: number[], b: number[], cap = 1500, work?: Work): Int32Array {
	const ab = new Int32Array(a.length).fill(-1);
	let s = 0;
	let ae = a.length;
	let be = b.length;
	while (s < ae && s < be && a[s] === b[s]) (ab[s] = s), s++;
	while (ae > s && be > s && a[ae - 1] === b[be - 1]) ab[--ae] = --be;
	if (s < ae && s < be) {
		// Was auf der anderen Seite gar nicht vorkommt, kann nicht passen.
		const inA = new Set<number>();
		const inB = new Set<number>();
		for (let i = s; i < ae; i++) inA.add(a[i]);
		for (let j = s; j < be; j++) inB.add(b[j]);
		const ai: number[] = [];
		const bi: number[] = [];
		for (let i = s; i < ae; i++) if (inB.has(a[i])) ai.push(i);
		for (let j = s; j < be; j++) if (inA.has(b[j])) bi.push(j);
		const x = ai.map((i) => a[i]);
		const y = bi.map((j) => b[j]);
		for (const [i, j] of myers(x, y, cap, work) ?? byRank(x, y)) ab[ai[i]] = bi[j];
	}
	slideDown(a, b, ab);
	return ab;
}

/** Diff nach Myers; `null`, wenn mehr als `cap` Unterschiede nötig wären oder der Rechenvorrat ausgeht. */
function myers(a: number[], b: number[], cap: number, work?: Work): [number, number][] | null {
	const n = a.length;
	const m = b.length;
	const max = Math.min(n + m, cap);
	const v = new Int32Array(2 * max + 3);
	const mid = max + 1;
	const trace: Int32Array[] = [];
	for (let d = 0; d <= max; d++) {
		if (work && (work.left -= d + 20) < 0) return null;
		trace.push(v.slice(mid - d, mid + d + 1)); // Stand vor Runde d, Diagonalen -d…d
		for (let k = -d; k <= d; k += 2) {
			let x = k === -d || (k !== d && v[mid + k - 1] < v[mid + k + 1]) ? v[mid + k + 1] : v[mid + k - 1] + 1;
			while (x < n && x - k < m && a[x] === b[x - k]) x++;
			v[mid + k] = x;
			if (x < n || x - k < m) continue;
			const out: [number, number][] = [];
			let i = n;
			let j = m;
			for (let e = d; e > 0; e--) {
				const t = trace[e];
				const q = i - j;
				const at = (r: number) => t[r + e];
				const pk = q === -e || (q !== e && at(q - 1) < at(q + 1)) ? q + 1 : q - 1;
				const px = at(pk);
				while (i > px && j > px - pk && i > 0 && j > 0 && a[i - 1] === b[j - 1]) out.push([--i, --j]);
				i = px;
				j = px - pk;
			}
			while (i > 0 && j > 0) out.push([--i, --j]);
			return out;
		}
	}
	return null;
}

/** Näherung: das k-te Vorkommen links gehört zum k-ten rechts; davon die längste aufsteigende Kette. */
function byRank(a: number[], b: number[]): [number, number][] {
	const where = new Map<number, number[]>();
	b.forEach((v, j) => (where.get(v) ?? where.set(v, []).get(v)!).push(j));
	const used = new Map<number, number>();
	const pairs: { i: number; j: number; prev: number }[] = [];
	const tails: number[] = [];
	a.forEach((v, i) => {
		const r = used.get(v) ?? 0;
		used.set(v, r + 1);
		const j = where.get(v)?.[r];
		if (j === undefined) return;
		let lo = 0;
		let hi = tails.length;
		while (lo < hi) {
			const m = (lo + hi) >> 1;
			if (pairs[tails[m]].j < j) lo = m + 1;
			else hi = m;
		}
		pairs.push({ i, j, prev: lo ? tails[lo - 1] : -1 });
		tails[lo] = pairs.length - 1;
	});
	const out: [number, number][] = [];
	for (let p = tails.at(-1) ?? -1; p >= 0; p = pairs[p].prev) out.push([pairs[p].i, pairs[p].j]);
	return out;
}

/** Bei gleichen Nachbarn ist die Lage einer reinen Einfügung/Löschung mehrdeutig: einheitlich so weit hinten wie möglich. */
function slideDown(a: number[], b: number[], ab: Int32Array) {
	const ba = new Int32Array(b.length).fill(-1);
	ab.forEach((j, i) => j >= 0 && (ba[j] = i));
	const slide = (seq: number[], own: Int32Array, other: Int32Array) => {
		for (let i = seq.length - 1; i >= 0; i--) {
			if (own[i] >= 0 || (i > 0 && own[i - 1] < 0)) continue;
			let s = i;
			let e = i;
			for (;;) {
				while (e < seq.length && own[e] < 0) e++;
				if (e >= seq.length || seq[s] !== seq[e] || own[e] !== (s ? own[s - 1] + 1 : 0)) break;
				own[s] = own[e];
				other[own[s]] = s;
				own[e] = -1;
				s++;
			}
		}
	};
	slide(b, ba, ab);
	slide(a, ab, ba);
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
