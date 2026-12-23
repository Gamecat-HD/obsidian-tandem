/**
 * `.ink`-Dateien (Ink Blocks, Format v1) als Y.Doc:
 *   meta:    Y.Map  { head: JSON-Kopf ohne `strokes` }
 *   strokes: Y.Map  { strokeId → Strich als JSON-Zeile, unverändert aus der Datei }
 *   order:   Y.Array<strokeId>
 * Striche sind unveränderlich (siehe mergeInk in Ink Blocks) – Mengenlogik genügt, gleichzeitiges
 * Zeichnen auf derselben Fläche geht nie verloren. Die Kodierung entspricht encodeInk byte-genau.
 */
import * as Y from "yjs";

export interface ParsedInk {
	head: Record<string, unknown>;
	order: string[];
	lines: Map<string, string>;
	/** Einträge ohne Strich-ID (werden übergangen) oder mit doppelten Schlüsseln: So schreibt kein Programm. `undefined`: nicht geprüft. */
	odd?: boolean;
}

export function parseInk(text: string): ParsedInk {
	const raw = JSON.parse(text) as Record<string, unknown>;
	if (raw?.v !== 1 || !Array.isArray(raw.strokes)) throw new Error("Keine .ink-Datei (v1)");
	const strokes = raw.strokes as { id?: unknown }[];
	delete raw.strokes;
	const order: string[] = [];
	const lines = new Map<string, string>();
	const odd = strokes.some((s) => typeof s?.id !== "string") || undefined;
	for (const s of strokes) {
		if (typeof s?.id !== "string" || lines.has(s.id)) continue;
		order.push(s.id);
		lines.set(s.id, JSON.stringify(s));
	}
	return { head: raw, order, lines, odd };
}

export function encodeParsed(p: ParsedInk): string {
	const headJson = JSON.stringify(p.head).slice(0, -1);
	const lines = p.order.map((id) => p.lines.get(id)).filter((l): l is string => !!l);
	return `${headJson},"strokes":[${lines.length ? `\n${lines.join(",\n")}\n` : ""}]}\n`;
}

export function inkParts(doc: Y.Doc) {
	return {
		meta: doc.getMap<string>("meta"),
		strokes: doc.getMap<string>("strokes"),
		order: doc.getArray<string>("order"),
	};
}

export function readInkDoc(doc: Y.Doc): ParsedInk | null {
	const { meta, strokes, order } = inkParts(doc);
	const headJson = meta.get("head");
	if (!headJson) return null;
	const seen = new Set<string>();
	const ids: string[] = [];
	for (const id of order.toArray()) {
		if (seen.has(id) || !strokes.has(id)) continue;
		seen.add(id);
		ids.push(id);
	}
	for (const id of strokes.keys()) if (!seen.has(id)) ids.push(id);
	return { head: JSON.parse(headJson), order: ids, lines: new Map(strokes.entries()) };
}

/**
 * Schneller Parser für das Standard-Zeilenformat von `encodeInk`/`encodeInkDoc` (ein Strich je Zeile):
 * spart JSON.parse + JSON.stringify für Tausende unveränderter Striche. Mit `known` (Striche der Grundlage) wird jede
 * Zeile, die nicht byte-gleich mit ihrem bekannten Strich ist, vollständig geparst. `null` bei jeder Abweichung vom
 * Format oder unlesbaren Zeile: Dann entscheidet `parseInk` über die ganze Datei.
 */
function parseInkFast(text: string, known?: Map<string, string>): ParsedInk | null {
	const nl = text.indexOf("\n");
	if (nl === -1) return null;
	const first = text.slice(0, nl);
	if (!first.endsWith(',"strokes":[')) return null;
	let head: Record<string, unknown>;
	try {
		head = JSON.parse(first.slice(0, -12) + "}") as Record<string, unknown>;
	} catch {
		return null;
	}
	if (head?.v !== 1) return null;
	let end = text.length;
	while (end > nl && (text.charCodeAt(end - 1) === 10 || text.charCodeAt(end - 1) === 13)) end--;
	if (!text.slice(end - 2, end).startsWith("]}")) return null;
	end -= 2;
	if (end > nl && text.charCodeAt(end - 1) === 10) end--;
	if (end > nl && text.charCodeAt(end - 1) === 13) end--;
	const order: string[] = [];
	const lines = new Map<string, string>();
	let odd = false;
	let pos = nl + 1;
	while (pos < end) {
		let lineEnd = text.indexOf("\n", pos);
		if (lineEnd === -1 || lineEnd > end) lineEnd = end;
		let e = lineEnd;
		if (e > pos && text.charCodeAt(e - 1) === 13) e--;
		// Komma nach jedem Strich außer dem letzten, sonst fehlt etwas.
		const comma = e > pos && text.charCodeAt(e - 1) === 44;
		if (comma !== lineEnd < end) return null;
		if (comma) e--;
		const line = text.slice(pos, e);
		pos = lineEnd + 1;
		if (!line.startsWith('{"id":"') || !line.endsWith("}")) return null;
		const q = line.indexOf('"', 7);
		if (q === -1) return null;
		const id = line.slice(7, q);
		if (id.includes("\\")) return null;
		let stored = line;
		if (known && known.get(id) !== line) {
			let obj: { id?: unknown };
			try {
				obj = JSON.parse(line) as { id?: unknown };
			} catch {
				return null;
			}
			if (obj.id !== id) throw new Error("Beschädigte .ink-Datei: Strich mit zwei Kennungen");
			stored = JSON.stringify(obj);
			if (stored !== line && hasDoubleKeys(line, obj)) odd = true;
		}
		if (!lines.has(id)) {
			order.push(id);
			lines.set(id, stored);
		}
	}
	return { head, order, lines, odd };
}

export function encodeInkDoc(doc: Y.Doc): string | null {
	const { meta, strokes, order } = inkParts(doc);
	const headJson = meta.get("head");
	if (!headJson) return null;
	const seen = new Set<string>();
	const lines: string[] = [];
	for (const id of order.toArray()) {
		if (seen.has(id)) continue;
		const line = strokes.get(id);
		if (!line) continue;
		seen.add(id);
		lines.push(line);
	}
	for (const [id, line] of strokes.entries()) {
		if (!seen.has(id) && line) lines.push(line);
	}
	return `${headJson.slice(0, -1)},"strokes":[${lines.length ? `\n${lines.join(",\n")}\n` : ""}]}\n`;
}

/** Steht im JSON-Text ein Schlüssel doppelt? (`JSON.parse` nimmt stillschweigend den letzten.) */
function hasDoubleKeys(json: string, parsed: unknown): boolean {
	let n = 0;
	for (const m of json.matchAll(/"(?:[^"\\]|\\.)*"(\s*:)?/g)) if (m[1]) n++;
	const count = (v: unknown): number => {
		if (typeof v !== "object" || v === null) return 0;
		const values = Object.values(v);
		return values.reduce((sum: number, x) => sum + count(x), Array.isArray(v) ? 0 : values.length);
	};
	return n !== count(parsed);
}

/** Inhalt eines Strichs unabhängig von Schlüsselreihenfolge, Zahlenschreibweise und weggelassenen Schaltern (`sp`, `sh`). */
function sameStroke(a: string, b: string): boolean {
	const norm = (line: string) => {
		const s = JSON.parse(line) as Record<string, unknown>;
		for (const k of ["sp", "sh"]) {
			if (s[k] === true) s[k] = 1;
			else if (s[k] === false || s[k] === 0 || s[k] === null) delete s[k];
		}
		return JSON.stringify(Object.keys(s).sort().map((k) => [k, s[k]]));
	};
	return norm(a) === norm(b);
}

/** Längster gemeinsamer Anfang (`back`: längstes gemeinsames Ende) einer Zeile mit irgendeiner aus `lines`. */
function longestCommon(lines: string[], back: boolean): (line: string) => number {
	const cmp = (a: string, b: string) => {
		const n = common(a, b, back);
		// Zu Ende: das kürzere zuerst
		const at = (s: string) => (n >= s.length ? -1 : s.charCodeAt(back ? s.length - 1 - n : n));
		return at(a) - at(b);
	};
	const sorted = [...lines].sort(cmp);
	// Die ähnlichste Zeile steht sortiert direkt neben der gesuchten.
	return (line) => {
		let lo = 0;
		let hi = sorted.length;
		while (lo < hi) {
			const mid = (lo + hi) >> 1;
			if (cmp(sorted[mid], line) < 0) lo = mid + 1;
			else hi = mid;
		}
		return Math.max(lo > 0 ? common(sorted[lo - 1], line, back) : 0, lo < sorted.length ? common(sorted[lo], line, back) : 0);
	};
}

/** Länge des gemeinsamen Anfangs bzw. (`back`) Endes. */
function common(a: string, b: string, back = false): number {
	const max = Math.min(a.length, b.length);
	let n = 0;
	if (back) while (n < max && a.charCodeAt(a.length - 1 - n) === b.charCodeAt(b.length - 1 - n)) n++;
	else while (n < max && a.charCodeAt(n) === b.charCodeAt(n)) n++;
	return n;
}

/**
 * Fehlen in der Datei Striche der Grundlage, weil sie beschädigt ist (Loch mitten in der Datei), statt radiert?
 * Ein Loch kann zwei Striche zu einem gültigen verschmelzen, das JSON allein verrät es dann nicht. Erkennbar an:
 *  - ein Eintrag hat keine Strich-ID mehr oder doppelte Schlüssel (`odd`),
 *  - ein bekannter Strich hat anderen Inhalt (Striche sind unveränderlich),
 *  - ein neuer Strich besteht genau aus dem Anfang und dem Ende fehlender Striche, oder
 *  - die Datei ist die Grundlage mit einem Loch, aber nicht mehr im Zeilenformat.
 */
function lostByDamage(base: ParsedInk, baseText: string, disk: ParsedInk, diskText: string): boolean {
	const missing = base.order.filter((id) => !disk.lines.has(id)).map((id) => base.lines.get(id)!);
	if (!missing.length) return false;
	if (disk.odd ?? hasDoubleKeys(diskText, JSON.parse(diskText))) return true;
	const added: string[] = [];
	for (const [id, line] of disk.lines) {
		const was = base.lines.get(id);
		if (was === undefined) added.push(line);
		else if (was !== line && !sameStroke(was, line)) return true;
	}
	if (added.length) {
		const start = longestCommon(missing, false);
		const end = longestCommon(missing, true);
		if (added.some((line) => start(line) + end(line) >= line.length)) return true;
	}
	const a = baseText.replaceAll("\r\n", "\n");
	const b = diskText.replaceAll("\r\n", "\n");
	const lines = disk.order.map((id) => disk.lines.get(id)!);
	const head = b.slice(0, b.indexOf('"strokes":[') + 11);
	if (b.trimEnd() === head + (lines.length ? `\n${lines.join(",\n")}\n]}` : "]}")) return false;
	return common(a, b) + common(a, b, true) >= b.length;
}

const headEq = (a: Record<string, unknown>, b: Record<string, unknown>) => JSON.stringify(a) === JSON.stringify(b);

/**
 * Änderungen der Datei (gegenüber `base`) ins Doc übernehmen.
 * Ohne `base` (Datei kennt dieses Gerät noch nicht): nur hinzufügen, nie löschen.
 */
export function applyInkFile(doc: Y.Doc, diskText: string, baseText: string | undefined, origin?: unknown) {
	// Häufigster Fall beim Zeichnen: neue Striche wurden hinten an das kanonische `.ink`-Format angehängt
	// (Kopf und alle bisherigen Striche byte-identisch) → nur den angehängten Teil parsen.
	if (baseText !== undefined && baseText.endsWith("\n]}\n") && diskText.length > baseText.length && diskText.endsWith("\n]}\n")) {
		const prefixLen = baseText.length - 4;
		if (diskText.startsWith(baseText.slice(0, prefixLen)) && diskText.startsWith(",\n", prefixLen)) {
			const tail = diskText.slice(prefixLen + 2, -4);
			const rawLines = tail.split(",\n");
			const added: [string, string][] = [];
			let ok = true;
			for (const line of rawLines) {
				try {
					const obj = JSON.parse(line) as { id?: unknown };
					if (typeof obj?.id !== "string") {
						ok = false;
						break;
					}
					added.push([obj.id, JSON.stringify(obj)]);
				} catch {
					ok = false;
					break;
				}
			}
			if (ok) {
				const { meta, strokes, order } = inkParts(doc);
				if (meta.get("head")) {
					doc.transact(() => {
						for (const [id, line] of added) {
							if (!strokes.has(id)) {
								strokes.set(id, line);
								order.push([id]);
							}
						}
					}, origin);
					return;
				}
			}
		}
	}
	let base: ParsedInk | null = null;
	if (baseText !== undefined) {
		try {
			base = parseInkFast(baseText) ?? parseInk(baseText);
		} catch {
			base = null;
		}
	}
	const disk = (base && parseInkFast(diskText, base.lines)) ?? parseInk(diskText);
	if (base && lostByDamage(base, baseText!, disk, diskText)) throw new Error("Beschädigte .ink-Datei: Striche fehlen mitten in der Datei");
	const { meta, strokes, order } = inkParts(doc);
	doc.transact(() => {
		const curHead = meta.get("head");
		if (!curHead) {
			meta.set("head", JSON.stringify(disk.head));
		} else if (!base || !headEq(base.head, disk.head)) {
			const cur = JSON.parse(curHead) as Record<string, unknown>;
			// Höhe wächst nur (Fläche wird beim Schreiben länger) – nie durch einen älteren Stand kürzen.
			const h = Math.max(Number(cur.h) || 0, Number(disk.head.h) || 0);
			const next = base ? { ...disk.head, h } : { ...cur, ...disk.head, h };
			if (!headEq(cur, next)) meta.set("head", JSON.stringify(next));
		}
		for (const id of disk.order) {
			if (base?.lines.has(id)) continue;
			if (!strokes.has(id)) {
				strokes.set(id, disk.lines.get(id)!);
				order.push([id]);
			}
		}
		if (base) {
			let deleted = false;
			for (const id of base.order) {
				if (disk.lines.has(id) || !strokes.has(id)) continue;
				strokes.delete(id);
				deleted = true;
			}
			// `order` nur bei tatsächlichen Löschungen aufräumen.
			if (deleted) {
				const arr = order.toArray();
				for (let i = arr.length - 1; i >= 0; i--) if (!strokes.has(arr[i])) order.delete(i, 1);
			}
		}
	}, origin);
}
