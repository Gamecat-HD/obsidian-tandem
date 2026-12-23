import { matchSeq } from "./diff";

export interface Edit {
	from: number;
	to: number;
	insert: string;
}

/** Text als Zeilen ohne Umbruch; `eol` ist der Umbruch danach (letzte Zeile: ""). */
interface Lines {
	text: string[];
	eol: string[];
	start: number[];
	/** Einheitlicher Umbruch der Datei; "" = keiner vorhanden, `null` = gemischt */
	style: string | null;
}

/** Zeile des Ergebnisses; `t` = Zeile in `theirs`, aus der sie hervorgeht (-1: neu eingefügt). */
interface Out {
	text: string;
	eol: string;
	t: number;
}

/** Einfügung an einer Stelle der Grundlage; `soft` = leere Zeile der Grundlage, die die andere Seite überschrieben hat. */
interface Line {
	text: string;
	eol: string;
	i: number;
	soft?: boolean;
}

const ALNUM = /[\p{L}\p{N}]/u;
const TOKEN =
	/\p{N}+(?:[:.,/-]\p{N}+)*|[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]|\p{Extended_Pictographic}[\p{Extended_Pictographic}\p{Emoji_Modifier}\ufe0f\u200d]*|[\p{L}\p{M}_][\p{L}\p{M}\p{N}_]*|\s+|[^]/gu;
/** Gerüst ohne eigenen Inhalt (Codezaun, Callout ohne Titel): kein Hinweis auf eine gemeinsame Einfügung */
const SCAFFOLD = /^[\s>]*(?:(?:```|~~~)\s*\S*|\[![^\]]*\][+-]?)\s*$/;

const blank = (s: string) => s.trim() === "";
const telling = (s: string) => ALNUM.test(s) && !SCAFFOLD.test(s);
const weight = (s: string) => (s.match(/[\p{L}\p{N}]/gu) ?? []).length;
const isHigh = (s: string, i: number) => (s.charCodeAt(i) & 0xfc00) === 0xd800;
const isLow = (s: string, i: number) => (s.charCodeAt(i) & 0xfc00) === 0xdc00;

function commonPrefix(a: string, b: string): number {
	const n = Math.min(a.length, b.length);
	let p = 0;
	while (p < n && a.charCodeAt(p) === b.charCodeAt(p)) p++;
	return p > 0 && isHigh(a, p - 1) ? p - 1 : p;
}

/** Gemeinsames Ende, höchstens `max` Zeichen (damit es sich nicht mit dem Anfang überschneidet). */
function commonSuffix(a: string, b: string, max: number): number {
	let s = 0;
	while (s < max && a.charCodeAt(a.length - 1 - s) === b.charCodeAt(b.length - 1 - s)) s++;
	return s > 0 && isLow(a, a.length - s) ? s - 1 : s;
}

/** Würde beim Weitertippen eine Zahl länger (`Raum 1` → `Raum 12`)? Dann sind es zwei Werte, kein Zwischenstand. */
const extendsNumber = (before: string, added: string) => /\p{N}$/u.test(before) && /^[:.,/-]?\p{N}/u.test(added);

/** Ist `long` ein weitergetipptes `short`? Dahinter dürfen nur Satzzeichen stehen (`[[So]]` → `[[So geht's]]`). */
function grows(short: string, long: string): boolean {
	if (short.length > long.length) return false;
	if (long.startsWith(short)) return !extendsNumber(short, long.slice(short.length));
	const p = commonPrefix(short, long);
	const rest = short.slice(p);
	return ALNUM.test(short.slice(0, p)) && !ALNUM.test(rest) && long.endsWith(rest) && !/\p{N}$/u.test(short.slice(0, p));
}

function splitLines(s: string): Lines {
	const text: string[] = [];
	const eol: string[] = [];
	const start: number[] = [];
	let style: string | null = "";
	let pos = 0;
	for (;;) {
		const n = s.indexOf("\n", pos);
		start.push(pos);
		if (n < 0) {
			text.push(s.slice(pos));
			eol.push("");
			return { text, eol, start, style };
		}
		const cr = n > pos && s.charCodeAt(n - 1) === 13;
		const e = cr ? "\r\n" : "\n";
		text.push(s.slice(pos, cr ? n - 1 : n));
		eol.push(e);
		if (style === "") style = e;
		else if (style !== e) style = null;
		pos = n + 1;
	}
}

/** Vergibt gleiche Nummern für gleiche Texte. */
function numberer() {
	const ids = new Map<string, number>();
	return (s: string) => {
		let id = ids.get(s);
		if (id === undefined) ids.set(s, (id = ids.size));
		return id;
	};
}

/**
 * Änderungen innerhalb einer Zeile, wortweise. Ein geändertes Wort gilt als Ganzes ersetzt, außer es wurde nur
 * hinein- oder herausgetippt; Zahlen, Datum und Uhrzeit bleiben immer ganz.
 */
function lineEdits(a: string, b: string): Edit[] {
	const x = a.match(TOKEN) ?? [];
	const y = b.match(TOKEN) ?? [];
	const id = numberer();
	const ab = matchSeq(x.map(id), y.map(id), 500);
	const out: Edit[] = [];
	let i = 0;
	let j = 0;
	let pos = 0;
	while (i < x.length || j < y.length) {
		if (i < x.length && ab[i] === j) {
			pos += x[i++].length;
			j++;
			continue;
		}
		let del = "";
		let ins = "";
		while (i < x.length && ab[i] < 0) del += x[i++];
		const end = i < x.length ? ab[i] : y.length;
		while (j < end) ins += y[j++];
		const e = { from: pos, to: pos + del.length, insert: ins };
		pos = e.to;
		if (del && ins && !/\p{N}/u.test(del)) {
			const p = commonPrefix(del, ins);
			const s = commonSuffix(del, ins, Math.min(del.length, ins.length) - p);
			if (p + s === del.length || p + s === ins.length) {
				e.from += p;
				e.to -= s;
				e.insert = ins.slice(p, ins.length - s);
			}
		}
		out.push(e);
	}
	return out;
}

/** Ersetzungen, zwischen denen nur Satz-/Leerzeichen stehen, gehören zusammen. */
function joinEdits(base: string, edits: Edit[]): Edit[] {
	const out: Edit[] = [];
	for (const e of edits) {
		const l = out.at(-1);
		const replaces = (r: Edit) => r.to > r.from && r.insert !== "";
		if (l && (replaces(l) || replaces(e)) && !ALNUM.test(base.slice(l.to, e.from))) {
			l.insert += base.slice(l.to, e.from) + e.insert;
			l.to = e.to;
		} else out.push({ ...e });
	}
	return out;
}

/** Sind zwei benachbarte Einfügungen in einer Zeile zwei Werte für dasselbe Feld? Dann nicht nebeneinanderstellen. */
function clash(base: string, a: Edit, b: Edit): boolean {
	if (/\p{N}/u.test(a.insert) && /\p{N}/u.test(b.insert)) return true;
	if (!ALNUM.test(a.insert) || !ALNUM.test(b.insert)) return false;
	const spaced = b.from > a.to || /\s$/.test(a.insert) || /^\s/.test(b.insert);
	if (!spaced) return true;
	// Leeres Feld (`Preis: `, `|  |`, `[[]]`); an fertigen Text angehängte Wörter dürfen zusammen stehen
	if (/[:=|([{]\s*$/.test(base.slice(0, a.from))) return true;
	return !ALNUM.test(base.slice(b.to)) && (!/^\s/.test(a.insert) || !/^\s/.test(b.insert));
}

/** Beide Seiten haben dieselbe Zeile geändert. `null`: an derselben Stelle verschieden → beide Fassungen behalten. */
function mergeLine(base: string, mine: string, theirs: string): string | null {
	if (mine === theirs) return mine;
	const m = lineEdits(base, mine);
	const t = lineEdits(base, theirs);
	// Mehrere Wörter ersetzt: eher eine neue, ähnliche Zeile als eine Korrektur → nicht mischen.
	const rewritten = (l: Edit[]) => l.filter((e) => ALNUM.test(base.slice(e.from, e.to)) && ALNUM.test(e.insert)).length > 1;
	if (rewritten(m) || rewritten(t)) return null;
	const M = joinEdits(base, m);
	const T = joinEdits(base, t);
	const out: Edit[] = [];
	let i = 0;
	let j = 0;
	while (i < M.length && j < T.length) {
		const x = M[i];
		const y = T[j];
		const xDel = x.insert === "";
		const yDel = y.insert === "";
		if (x.from === y.from && x.to === y.to) {
			let insert: string;
			if (x.insert === y.insert) insert = x.insert;
			else if (grows(x.insert, y.insert)) insert = y.insert;
			else if (grows(y.insert, x.insert)) insert = x.insert;
			else {
				if (x.to > x.from || !ALNUM.test(base)) return null;
				const p = commonPrefix(x.insert, y.insert);
				if (clash(base, x, y)) return null;
				if (p >= 4 || commonSuffix(x.insert, y.insert, Math.min(x.insert.length, y.insert.length) - p) >= 4) return null;
				insert = x.insert + y.insert;
			}
			out.push({ from: x.from, to: x.to, insert });
			i++;
			j++;
			continue;
		}
		const overlap = x.from < y.to && y.from < x.to;
		if (overlap && xDel && yDel) {
			const from = Math.min(x.from, y.from);
			if (x.to >= y.to) (M[i] = { ...x, from }), j++;
			else (T[j] = { ...y, from }), i++;
		} else if (overlap && xDel) i++; // Geändertes bleibt, auch wenn die andere Seite es gelöscht hat
		else if (overlap && yDel) j++;
		else if (overlap) return null;
		else {
			const xFirst = x.from < y.from || (x.from === y.from && x.to < y.to);
			const [a, b] = xFirst ? [x, y] : [y, x];
			if (a.to === b.from && !xDel && !yDel && ALNUM.test(a.insert.slice(-1)) && ALNUM.test(b.insert[0])) return null;
			if (!xDel && !yDel && blank(base.slice(a.to, b.from)) && clash(base, a, b)) return null;
			out.push(a);
			if (xFirst) i++;
			else j++;
		}
	}
	out.push(...M.slice(i), ...T.slice(j));
	return applyEdits(base, out.reverse());
}

/** Vergleicht Zeilen: Ist die eine aus der anderen hervorgegangen? 0 = nein, sonst Maß für die Ähnlichkeit. */
function similarity() {
	const cache = new Map<string, { bag: Map<string, number>; sum: number }>();
	const words = (s: string) => {
		let w = cache.get(s);
		if (!w) {
			const bag = new Map<string, number>();
			let sum = 0;
			for (const t of s.match(TOKEN) ?? [])
				if (ALNUM.test(t)) {
					bag.set(t, (bag.get(t) ?? 0) + 1);
					sum += t.length;
				}
			cache.set(s, (w = { bag, sum }));
		}
		return w;
	};
	return (a: string, b: string): number => {
		if (blank(a) || blank(b)) return 0;
		const p = commonPrefix(a, b);
		const s = commonSuffix(a, b, Math.min(a.length, b.length) - p);
		if (p + s === a.length) return 1;
		const A = words(a);
		const B = words(b);
		if (!A.sum || !B.sum) return 0;
		let same = 0;
		for (const [t, n] of A.bag) same += t.length * Math.min(n, B.bag.get(t) ?? 0);
		const edge = weight(a.slice(0, p)) + weight(a.slice(a.length - s));
		const r = Math.max(same, edge) / A.sum;
		return r >= 0.5 || (p + s === b.length && r >= 0.3) ? Math.min(r, 1) : 0;
	};
}

interface Side {
	/** Je Zeile der Grundlage: Zeile auf dieser Seite oder -1 (gelöscht) */
	at: Int32Array;
	/** Leere Zeile der Grundlage, an deren Stelle diese Seite etwas geschrieben hat */
	filled: Uint8Array;
}

/** Ordnet die Zeilen der Grundlage denen einer Seite zu, auch geänderte. */
function align(base: Lines, side: Lines, id: (s: string) => number, like: (a: string, b: string) => number): Side {
	const ids = base.text.map(id);
	const at = matchSeq(ids, side.text.map(id));
	// Eine verschobene Zeile ist keine geänderte Fassung einer anderen.
	const known = new Set(ids);
	const alike = (b: number, s: number) => (known.has(id(side.text[s])) ? 0 : like(base.text[b], side.text[s]));
	const filled = new Uint8Array(base.text.length);
	let j0 = 0;
	for (let i = 0; i < at.length; i++) {
		if (at[i] >= 0) {
			j0 = at[i] + 1;
			continue;
		}
		let e = i;
		while (e < at.length && at[e] < 0) e++;
		const j1 = e < at.length ? at[e] : side.text.length;
		const n = e - i;
		const m = j1 - j0;
		if (m > 0) for (let k = i; k < e; k++) if (blank(base.text[k])) filled[k] = 1;
		if (n * m <= 400) {
			// Beste Zuordnung in gleicher Reihenfolge
			const w = m + 1;
			const best = new Float64Array((n + 1) * w);
			const sim = new Float64Array(n * m);
			for (let r = n - 1; r >= 0; r--)
				for (let c = m - 1; c >= 0; c--) {
					const s = (sim[r * m + c] = alike(i + r, j0 + c));
					best[r * w + c] = Math.max(best[(r + 1) * w + c], best[r * w + c + 1], s ? s + best[(r + 1) * w + c + 1] : 0);
				}
			for (let r = 0, c = 0; r < n && c < m; ) {
				const s = sim[r * m + c];
				if (s && best[r * w + c] === s + best[(r + 1) * w + c + 1]) at[i + r++] = j0 + c++;
				else if (best[r * w + c] === best[(r + 1) * w + c]) r++;
				else c++;
			}
		} else {
			let c = j0;
			for (let r = i; r < e; r++)
				for (let k = c; k < Math.min(j1, c + 8); k++)
					if (alike(r, k)) {
						at[r] = k;
						c = k + 1;
						break;
					}
		}
		i = e - 1;
		j0 = j1;
	}
	return { at, filled };
}

const newLine = (l: Line, t = -1): Out => ({ text: l.text, eol: l.eol, t });
/** Gemeinsame Zeile beider Seiten, die längere Fassung */
const joint = (m: Line, t: Line): Out => (m.text.length > t.text.length ? newLine(m, t.i) : newLine(t, t.i));

/** Enthält `long` alle Zeilen von `short` in dieser Reihenfolge (die letzte evtl. weitergetippt)? Liefert die Partner. */
function contained(short: Line[], long: Line[]): number[] | null {
	let last = short.length - 1;
	while (last > 0 && blank(short[last].text)) last--;
	const partner: number[] = [];
	let p = 0;
	for (let i = 0; i < short.length; i++) {
		const s = short[i].text;
		let j = p;
		while (j < long.length && long[j].text !== s) j++;
		if (j === long.length && i === last && !blank(s)) for (j = p; j < long.length && !grows(s, long[j].text); ) j++;
		if (j === long.length) {
			if (i < last || !blank(s) || p >= long.length) return null;
			partner.push(-1); // leere Zeile, in der inzwischen etwas steht
			continue;
		}
		partner.push(j);
		p = j + 1;
	}
	return partner;
}

/**
 * Beide Seiten haben an derselben Stelle der Grundlage eingefügt. Gemeinsames steht nur einmal da (dann war die
 * Grundlage veraltet), alles andere bleibt als ganzer Block untereinander.
 */
function mergeBlocks(M: Line[], T: Line[], mineFirst: boolean, linked = false): Out[] {
	const hardM = M.filter((l) => !l.soft);
	const hardT = T.filter((l) => !l.soft);
	if (!hardM.length) return hardT.map((l) => newLine(l, l.i));
	if (!hardT.length) return hardM.map((l) => newLine(l));
	const inMine = contained(hardT, M);
	if (contained(hardM, T) && !(inMine && M.length > T.length)) return T.map((l) => newLine(l, l.i));
	if (inMine) {
		const t = new Map<number, number>();
		inMine.forEach((m, k) => m >= 0 && t.set(m, hardT[k].i));
		return M.map((l, k) => newLine(l, t.get(k) ?? -1));
	}
	M = hardM;
	T = hardT;
	// Gleicher Anfang, gleiches Ende
	const chain = (at: (l: Line[], k: number) => Line, max: number) => {
		let n = 0;
		let sure = linked;
		for (; n < max; n++) {
			const m = at(M, n).text;
			const t = at(T, n).text;
			if (m !== t && (blank(m) || blank(t) || !(grows(m, t) || grows(t, m)))) break;
			sure ||= telling(m.length < t.length ? m : t);
		}
		return sure ? n : 0;
	};
	const max = Math.min(M.length, T.length);
	const head = chain((l, k) => l[k], max);
	const tail = chain((l, k) => l[l.length - 1 - k], max - head);
	const pre = Array.from({ length: head }, (_, k) => joint(M[k], T[k]));
	const post = Array.from({ length: tail }, (_, k) => joint(M[M.length - tail + k], T[T.length - tail + k]));
	M = M.slice(head, M.length - tail);
	T = T.slice(head, T.length - tail);
	return [...pre, ...mergeMiddle(M, T, mineFirst), ...post];
}

function mergeMiddle(M: Line[], T: Line[], mineFirst: boolean): Out[] {
	const both = () => {
		const m = M.map((l) => newLine(l));
		const t = T.map((l) => newLine(l, l.i));
		return mineFirst ? [...m, ...t] : [...t, ...m];
	};
	if (!M.length || !T.length) return both();
	// Derselbe Block, von beiden weiterbearbeitet: überwiegend gleich, oder zwischen gemeinsamen Zeilen hat jeweils nur
	// eine Seite Eigenes. Sonst nicht zeilenweise verzahnen.
	const id = numberer();
	const mt = matchSeq(M.map((l) => id(l.text)), T.map((l) => id(l.text)));
	const sum = (l: Line[]) => l.reduce((n, x) => n + weight(x.text), 0);
	const shared = M.reduce((n, l, i) => n + (mt[i] >= 0 && telling(l.text) ? weight(l.text) : 0), 0);
	let woven = false;
	for (let i = 0, m = 0, t = 0; i <= M.length; i++) {
		const j = i < M.length ? mt[i] : T.length;
		if (j < 0) continue;
		if (i > m && j > t) woven = true;
		m = i + 1;
		t = j + 1;
	}
	if (!shared || (woven && shared < 0.7 * Math.min(sum(M), sum(T)))) return both();
	const out: Out[] = [];
	let m0 = 0;
	let t0 = 0;
	for (let i = 0; i < M.length; ) {
		let e = i;
		let sure = false;
		while (e < M.length && mt[e] >= 0 && (e === i || mt[e] === mt[e - 1] + 1)) sure = telling(M[e++].text) || sure;
		if (sure) {
			out.push(...mergeBlocks(M.slice(m0, i), T.slice(t0, mt[i]), mineFirst, true));
			for (let k = i; k < e; k++) out.push(newLine(T[mt[k]], T[mt[k]].i));
			m0 = e;
			t0 = mt[e - 1] + 1;
		}
		i = Math.max(e, i + 1);
	}
	out.push(...mergeBlocks(M.slice(m0), T.slice(t0), mineFirst, true));
	return out;
}

/** Reine Einfügekette: Enthält `long` jede Zeile von `short` in dieser Reihenfolge? */
function subsequence(short: string[], long: string[]): boolean {
	let j = 0;
	for (const s of short) {
		while (j < long.length && long[j] !== s) j++;
		if (j++ >= long.length) return false;
	}
	return true;
}

/** Entsteht `long` aus `short` durch eine einzige Einfügung? Liefert deren Stelle in `short`, sonst -1. */
function insertedAt(short: string, long: string): number {
	if (short.length > long.length) return -1;
	const p = commonPrefix(short, long);
	return p + commonSuffix(short, long, short.length - p) === short.length ? p : -1;
}

/** Ist `older` ein Zwischenstand derselben Eingabe wie `newer` (dahinter in der Zeile höchstens Satzzeichen)? */
function typedOn(base: string, older: string, newer: string): boolean {
	const p = insertedAt(older, newer);
	if (p < 0 || insertedAt(base, older) < 0) return false;
	if (extendsNumber(older.slice(Math.max(0, p - 2), p), newer.slice(p, p + 4))) return false;
	const end = older.indexOf("\n", p);
	const rest = older.slice(p, end < 0 ? undefined : end).trim();
	return !rest || (!ALNUM.test(rest) && !/\p{N}$/u.test(older.slice(0, p)));
}

/** Zeilenweise Zusammenführung; Positionen der Grundlage, die auf beiden Seiten noch stehen, trennen die Bereiche. */
function mergeLines(B: Lines, M: Lines, T: Lines): Out[] {
	const id = numberer();
	const like = similarity();
	const mine = align(B, M, id, like);
	const theirs = align(B, T, id, like);
	const pick = (b: string, m: string, t: string) => (m === b ? t : m);
	const mixed = B.style === null || M.style === null || T.style === null;
	const style = mixed ? null : pick(B.style!, M.style!, T.style!) || T.style || M.style;
	const out: Out[] = [];
	let m0 = 0;
	let t0 = 0;
	/** Erste Grundlagenzeile des laufenden Bereichs */
	let b0 = 0;
	const flush = (m1: number, t1: number, b1: number) => {
		if (m0 < m1 || t0 < t1) {
			// Unverändertes, das die andere Seite gelöscht hat, fällt weg; alles Neue und Geänderte bleibt.
			const collect = (L: Lines, own: Side, other: Side, from: number, to: number) => {
				const kept = new Map<number, number>();
				for (let b = b0; b < b1; b++) if (own.at[b] >= 0 && L.text[own.at[b]] === B.text[b]) kept.set(own.at[b], b);
				const lines: Line[] = [];
				for (let i = from; i < to; i++) {
					const b = kept.get(i);
					if (b === undefined) lines.push({ text: L.text[i], eol: style ?? L.eol[i], i });
					else if (other.filled[b]) lines.push({ text: L.text[i], eol: style ?? L.eol[i], i, soft: true });
				}
				// Vor welcher Grundlagenzeile steht die erste Einfügung?
				const first = lines.find((l) => !l.soft)?.i ?? to;
				let gap = b0;
				for (let b = b0; b < b1; b++) if (own.at[b] >= 0 && own.at[b] < first) gap = b + 1;
				return { lines, gap };
			};
			const m = collect(M, mine, theirs, m0, m1);
			const t = collect(T, theirs, mine, t0, t1);
			for (const o of mergeBlocks(m.lines, t.lines, m.gap <= t.gap)) out.push(o);
		}
		m0 = m1 + 1;
		t0 = t1 + 1;
		b0 = b1 + 1;
	};
	for (let b = 0; b < B.text.length; b++) {
		const m = mine.at[b];
		const t = theirs.at[b];
		if (m < 0 || t < 0) continue;
		const [bt, mt, tt] = [B.text[b], M.text[m], T.text[t]];
		const text = mt === bt ? tt : tt === bt ? mt : mergeLine(bt, mt, tt);
		if (text === null) continue;
		flush(m, t, b);
		out.push({ text, eol: pick(B.eol[b], M.eol[m], T.eol[t]), t });
	}
	flush(M.text.length, T.text.length, B.text.length);
	return withBreaks(out, T, M, style);
}

/** Frühere letzte Zeilen, die jetzt mittendrin stehen, brauchen einen Umbruch. */
function withBreaks(out: Out[], T: Lines, M: Lines, style: string | null = null): Out[] {
	const fallback = style || T.eol[0] || M.eol[0] || "\n";
	for (const o of out) o.eol ||= fallback;
	return out;
}

/** Ergebniszeilen als kleine Bearbeitungen von `theirs` (aufsteigend). */
function toEdits(theirs: string, T: Lines, out: Out[]): Edit[] {
	const edits: Edit[] = [];
	let pos = 0;
	let gap = "";
	const close = (to: number) => {
		const old = theirs.slice(pos, to);
		if (old !== gap) {
			const p = commonPrefix(old, gap);
			const s = commonSuffix(old, gap, Math.min(old.length, gap.length) - p);
			edits.push({ from: pos + p, to: to - s, insert: gap.slice(p, gap.length - s) });
		}
		gap = "";
	};
	out.forEach((o, k) => {
		if (k) gap += out[k - 1].eol;
		if (o.t < 0) {
			gap += o.text;
			return;
		}
		const from = T.start[o.t];
		const old = T.text[o.t];
		close(from);
		if (old !== o.text) for (const e of lineEdits(old, o.text)) edits.push({ from: from + e.from, to: from + e.to, insert: e.insert });
		pos = from + old.length;
	});
	close(theirs.length);
	return edits;
}

/** Ein Schlüssel der obersten Ebene samt allen Zeilen bis zum nächsten */
interface Block {
	key: string;
	lines: string[];
	/** Erste Zeile in der Datei */
	at: number;
}

/** Frontmatter am Dateianfang, sonst `null`. `end` = Zeile des schließenden `---`. */
function frontmatter(L: Lines): { blocks: Block[]; end: number } | null {
	if (!/^---\s*$/.test(L.text[0])) return null;
	const blocks: Block[] = [];
	const seen = new Map<string, number>();
	for (let i = 1; i < L.text.length; i++) {
		const line = L.text[i];
		if (/^---\s*$/.test(line)) return blocks.every((b) => !b.key && b.lines.some((l) => !blank(l))) && blocks.length ? null : { blocks, end: i };
		const key = /^("[^"]*"|'[^']*'|[^\s#:'"-][^:]*?|-[^\s:-][^:]*?)\s*:(?:\s|$)/.exec(line)?.[1].replace(/^(["'])(.*)\1$/, "$2");
		if (key !== undefined) {
			// Schon in der Datei doppelte Schlüssel getrennt führen
			const n = seen.get(key) ?? 0;
			seen.set(key, n + 1);
			blocks.push({ key: `${key}\n${n}`, lines: [line], at: i });
		} else if (blocks.length) blocks.at(-1)!.lines.push(line);
		else blocks.push({ key: "", lines: [line], at: i });
	}
	return null;
}

/** Listenpunkt, der auch in Klammern stehen darf */
const FLOW_ITEM = /"[^"\\]*"|'[^']*'|[^\s,[\]{}"'#][^,[\]{}"'#:]*/;
const FLOW = new RegExp(`^\\[\\s*(?:(?:${FLOW_ITEM.source})\\s*(?:,\\s*(?:${FLOW_ITEM.source})\\s*)*)?\\]$`);

/** Einfache Liste unter einem Schlüssel, als Zeilen (`- a`) oder in Klammern (`[a, b]`); sonst `null`. */
function listItems(b: Block | undefined): { items: string[]; flow: boolean } | null {
	if (!b) return { items: [], flow: false };
	const value = b.lines[0].slice(b.lines[0].indexOf(":") + 1).trim();
	const rest = b.lines.slice(1).filter((l) => !blank(l));
	if (FLOW.test(value)) return rest.length ? null : { items: (value.slice(1, -1).match(new RegExp(FLOW_ITEM, "g")) ?? []).map((x) => x.trim()), flow: true };
	const indent = /^\s*/.exec(rest[0] ?? "")![0];
	if (value || !rest.every((l) => l.startsWith(`${indent}- `))) return null;
	return { items: rest.map((l) => l.trim().slice(2).trim()), flow: false };
}

/** Beide Seiten haben denselben Schlüssel verschieden geändert: Listen vereinigen, sonst gilt `theirs`. */
function mergeBlock(b: Block | undefined, m: Block, t: Block): Out[] {
	const keep = t.lines.map((text, i) => ({ text, eol: "", t: t.at + i }));
	const [B, M, T] = [listItems(b) ?? { items: [] as string[] }, listItems(m), listItems(t)];
	if (M && T && (M.items.length || T.items.length)) {
		const gone = new Set(B.items.filter((x) => !M.items.includes(x)));
		const added = M.items.filter((x) => !B.items.includes(x) && !T.items.includes(x));
		if (T.flow) {
			const all = [...T.items.filter((x) => !gone.has(x)), ...added];
			// In Klammern trennen Kommas; Punkte mit Sonderzeichen lassen sich so nicht übernehmen
			if (added.some((x) => !FLOW.test(`[${x}]`) || (!/^["']/.test(x) && x.includes(",")))) return keep;
			const line = t.lines[0];
			return [{ ...keep[0], text: `${line.slice(0, line.indexOf("[") + 1)}${all.join(", ")}]` }, ...keep.slice(1)];
		}
		const out = keep.filter((o, i) => i === 0 || !gone.has(o.text.trim().slice(2).trim()));
		const like = [...t.lines.slice(1), ...m.lines.slice(1)].find((l) => !blank(l));
		const indent = /^\s*/.exec(like ?? "  ")![0];
		let end = out.length;
		while (end > 1 && blank(out[end - 1].text)) end--;
		out.splice(end, 0, ...added.map((x) => ({ text: `${indent}- ${x}`, eol: "", t: -1 })));
		return out;
	}
	// Nur weitergetippt (oder Wert erst auf einer Seite eingetragen)
	if (m.lines.length === 1 && t.lines.length === 1 && grows(t.lines[0], m.lines[0])) return [{ ...keep[0], text: m.lines[0] }];
	return keep;
}

/** Führt das Frontmatter nach Schlüsseln zusammen, damit keiner doppelt dasteht (sonst ungültiges YAML). */
function mergeFrontmatter(base: Block[], mine: Block[], theirs: Block[]): Out[] {
	const index = (l: Block[]) => new Map(l.map((b) => [b.key, b]));
	const [B, M, T] = [index(base), index(mine), index(theirs)];
	const same = (a?: Block, b?: Block) => a === b || (!!a && !!b && a.lines.join("\n") === b.lines.join("\n"));
	const fromMine = (m: Block, t?: Block): Out[] => {
		if (!t) return m.lines.map((text) => ({ text, eol: "", t: -1 }));
		// Unveränderte Zeilen als solche weitergeben, damit nur die Änderung geschrieben wird
		const id = numberer();
		const at = matchSeq(m.lines.map(id), t.lines.map(id));
		if (at[0] < 0) at[0] = 0;
		return m.lines.map((text, i) => ({ text, eol: "", t: at[i] < 0 ? -1 : t.at + at[i] }));
	};
	const out: { key: string; lines: Out[] }[] = [];
	for (const t of theirs) {
		const b = B.get(t.key);
		const m = M.get(t.key);
		if (same(m, b) || same(m, t)) out.push({ key: t.key, lines: mergeBlock(t, t, t) });
		else if (!m) {
			if (!same(t, b)) out.push({ key: t.key, lines: mergeBlock(t, t, t) });
		} else out.push({ key: t.key, lines: same(t, b) ? fromMine(m, t) : mergeBlock(b, m, t) });
	}
	// Nur bei `mine` vorhanden: neu, oder geändert und auf der anderen Seite gelöscht → hinter den Vorgänger
	mine.forEach((m, i) => {
		if (T.has(m.key) || same(m, B.get(m.key))) return;
		let at = 0;
		for (let k = i - 1; k >= 0 && !at; k--) at = out.findIndex((o) => o.key === mine[k].key) + 1;
		if (!at && m.key && out[0]?.key === "") at = 1;
		out.splice(at, 0, { key: m.key, lines: fromMine(m) });
	});
	return out.flatMap((o) => o.lines);
}

/** Haben beide Seiten Frontmatter, wird es getrennt vom Text zusammengeführt; sonst `null`. */
function withFrontmatter(base: string, B: Lines, M: Lines, T: Lines, mine: string, theirs: string): Edit[] | null {
	const m = frontmatter(M);
	const t = frontmatter(T);
	if (!m || !t) return null;
	const b = frontmatter(B);
	const body = (s: string, L: Lines, end: number) => (end + 1 < L.start.length ? s.slice(L.start[end + 1]) : "");
	const style = B.style === M.style ? T.style : M.style;
	const eol = style || T.eol[0];
	const inner = mergeFrontmatter(b?.blocks ?? [], m.blocks, t.blocks);
	const line = (i: number): Out => ({ text: T.text[i], eol, t: i });
	const head = [line(0), ...inner.map((o) => ({ ...o, eol })), line(t.end)];
	const closed = t.end + 1 < T.start.length;
	const split = closed ? T.start[t.end + 1] : theirs.length;
	const edits = rebaseText(b ? body(base, B, b.end) : base, body(mine, M, m.end), body(theirs, T, t.end));
	const below = edits.map((e) => ({ from: e.from + split, to: e.to + split, insert: closed ? e.insert : eol + e.insert }));
	const text = theirs.slice(0, split);
	// Die Zeile nach dem Ende gehört nur wegen des Umbruchs dazu
	if (closed) head.push({ text: "", eol: "", t: t.end + 1 });
	const known = [...T.text];
	if (closed) known[t.end + 1] = "";
	return [...below, ...toEdits(text, { ...T, text: known }, head).reverse()];
}

/**
 * 3-Wege-Zusammenführung: Die Änderungen base → `mine` werden zeilenweise auf `theirs` übertragen.
 * - Eingefügtes bleibt immer erhalten, auch mitten in einem Bereich, den die andere Seite gelöscht hat.
 * - Dieselbe Zeile an verschiedenen Stellen geändert: wortweise zusammengeführt; an derselben Stelle: beide Fassungen.
 * - An derselben Stelle eingefügt: Gemeinsames einmal (veraltete Grundlage), sonst beide Blöcke untereinander.
 * - Frontmatter: nach Schlüsseln, jeder nur einmal; bei widersprüchlichem Wert gilt `theirs`.
 * Liefert die Bearbeitungen relativ zu `theirs` (absteigend sortiert, direkt anwendbar).
 */
export function rebaseEdits(base: string, mine: string, theirs: string): Edit[] {
	return rebaseText(base, mine, theirs, true);
}

function rebaseText(base: string, mine: string, theirs: string, whole = false): Edit[] {
	if (mine === theirs || mine === base) return [];
	let B = splitLines(base);
	const M = splitLines(mine);
	const T = splitLines(theirs);
	if (base !== theirs) {
		const edits = whole ? withFrontmatter(base, B, M, T, mine, theirs) : null;
		if (edits) return edits;
		// Eine Seite hat nur eingefügt und die andere enthält das alles schon: Sie ist einfach der neuere Stand.
		const same = B.style === M.style && M.style === T.style;
		if (typedOn(base, mine, theirs) || (same && subsequence(B.text, M.text) && subsequence(M.text, T.text))) return [];
		if (typedOn(base, theirs, mine) || (same && subsequence(B.text, T.text) && subsequence(T.text, M.text))) B = T;
		// Leere Zeilen allein sind kein Anhaltspunkt: ganzen Text vergleichen, wenn beide Seiten etwas gemeinsam haben.
		else if (blank(base)) {
			const lines = (L: Lines) => L.text.map((text, i) => ({ text, eol: L.eol[i], i }));
			const out = mergeBlocks(lines(M), lines(T), true);
			if (out.length < M.text.length + T.text.length) return toEdits(theirs, T, withBreaks(out, T, M)).reverse();
		}
	}
	return toEdits(theirs, T, mergeLines(B, M, T)).reverse();
}

/** Wendet absteigend sortierte, überschneidungsfreie Bearbeitungen an. */
export function applyEdits(text: string, edits: Edit[]): string {
	const parts: string[] = [];
	let end = text.length;
	for (const e of edits) {
		parts.push(text.slice(e.to, end), e.insert);
		end = e.from;
	}
	parts.push(text.slice(0, end));
	return parts.reverse().join("");
}

/** 3-Wege-Merge als Text. */
export function merge3(base: string, mine: string, theirs: string): string {
	if (mine === base) return theirs;
	if (theirs === base) return mine;
	if (mine === theirs) return mine;
	return applyEdits(theirs, rebaseEdits(base, mine, theirs));
}
