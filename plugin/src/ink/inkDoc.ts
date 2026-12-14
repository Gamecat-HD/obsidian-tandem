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
}

export function parseInk(text: string): ParsedInk {
	const raw = JSON.parse(text) as Record<string, unknown>;
	if (raw?.v !== 1 || !Array.isArray(raw.strokes)) throw new Error("Keine .ink-Datei (v1)");
	const strokes = raw.strokes as { id?: unknown }[];
	delete raw.strokes;
	const order: string[] = [];
	const lines = new Map<string, string>();
	for (const s of strokes) {
		if (typeof s?.id !== "string" || lines.has(s.id)) continue;
		order.push(s.id);
		lines.set(s.id, JSON.stringify(s));
	}
	return { head: raw, order, lines };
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
 * spart JSON.parse + JSON.stringify für Tausende unveränderter Striche. Fällt bei abweichender Formatierung
 * auf `parseInk` zurück.
 */
function parseInkFast(text: string): ParsedInk | null {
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
	let pos = nl + 1;
	while (pos < end) {
		let lineEnd = text.indexOf("\n", pos);
		if (lineEnd === -1 || lineEnd > end) lineEnd = end;
		let e = lineEnd;
		if (e > pos && text.charCodeAt(e - 1) === 13) e--;
		if (e > pos && text.charCodeAt(e - 1) === 44 /* , */) e--;
		const line = text.slice(pos, e);
		pos = lineEnd + 1;
		if (!line.startsWith('{"id":"') || !line.endsWith("}")) return null;
		const q = line.indexOf('"', 7);
		if (q === -1) return null;
		const id = line.slice(7, q);
		if (id.includes("\\")) return null;
		if (!lines.has(id)) {
			order.push(id);
			lines.set(id, line);
		}
	}
	return { head, order, lines };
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
	const fastDisk = base ? parseInkFast(diskText) : null;
	const disk = fastDisk ?? parseInk(diskText);
	// Im Schnellpfad nur die tatsächlich neuen Striche per JSON.parse prüfen (defekte Datei wirft weiterhin).
	if (fastDisk) {
		for (const id of disk.order) {
			if (!base!.lines.has(id)) JSON.parse(disk.lines.get(id)!);
		}
	}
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
