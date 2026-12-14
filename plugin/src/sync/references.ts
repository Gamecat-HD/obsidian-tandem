/**
 * Wird ein gelöschter Anhang noch verwendet? Obsidian kennt nur Links im Fließtext. Verweise in Codeblöcken
 * (z. B. der Hintergrund eines Ink-Blocks, `bg: "[[Bild.jpg]]"`) sieht es nicht: Die Datei wirkt dann
 * ungenutzt und wird leicht gelöscht. Deshalb hier eine schlichte Textsuche nach dem Dateinamen.
 */

/** Kommt der Dateiname (auch URL-kodiert wie in `![](Mein%20Bild.png)`) im Text vor? */
export function mentions(text: string, path: string): boolean {
	const name = path.split("/").pop() ?? path;
	if (!name) return false;
	if (text.includes(name)) return true;
	const encoded = [encodeURI(name), name.replace(/ /g, "%20")];
	return encoded.some((n) => n !== name && text.includes(n));
}

export interface NoteSource {
	path: string;
	read(): Promise<string>;
}

/**
 * Notizen, die den Dateinamen noch nennen. `stillResolves(name, notePath)`: Löst der Name dort inzwischen auf eine
 * andere Datei auf (gleichnamige Datei woanders), ist der Verweis nicht kaputt und zählt nicht.
 */
export async function referencingNotes(
	path: string,
	notes: NoteSource[],
	stillResolves: (name: string, notePath: string) => boolean,
): Promise<string[]> {
	return (await referencingNotesMany([path], notes, stillResolves)).get(path) ?? [];
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function needlesFor(path: string): { name: string; needles: string[] } {
	const name = path.split("/").pop() ?? path;
	if (!name) return { name: "", needles: [] };
	const set = new Set<string>([name, encodeURI(name), name.replace(/ /g, "%20")]);
	return { name, needles: [...set] };
}

/** Wie `referencingNotes` für mehrere gelöschte Dateien – jede Notiz wird dabei nur einmal (und parallel) gelesen. */
export async function referencingNotesMany(
	paths: string[],
	notes: NoteSource[],
	stillResolves: (name: string, notePath: string) => boolean,
): Promise<Map<string, string[]>> {
	const out = new Map<string, string[]>(paths.map((p) => [p, []]));
	if (!paths.length || !notes.length) return out;
	const targets = paths.map((path) => ({ path, ...needlesFor(path) })).filter((t) => t.needles.length > 0);
	if (!targets.length) return out;
	// Ein gemeinsamer Vorfilter je Notiz überspringt >99 % der Notizen in einem einzelnen Durchlauf.
	const allNeedles = [...new Set(targets.flatMap((t) => t.needles))];
	const prefilter = new RegExp(allNeedles.map(escapeRe).join("|"));
	const hits: string[][] = Array.from({ length: notes.length }, () => []);
	let next = 0;
	const worker = async () => {
		while (next < notes.length) {
			const idx = next++;
			const n = notes[idx];
			const text = await n.read();
			if (!prefilter.test(text)) continue;
			for (const t of targets) {
				if (n.path === t.path) continue;
				if (!t.needles.some((needle) => text.includes(needle))) continue;
				if (stillResolves(t.name, n.path)) continue;
				hits[idx].push(t.path);
			}
		}
	};
	await Promise.all(Array.from({ length: Math.min(32, notes.length) }, worker));
	for (let i = 0; i < notes.length; i++) {
		for (const p of hits[i]) out.get(p)!.push(notes[i].path);
	}
	return out;
}
