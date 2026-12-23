import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { applyInkFile, encodeInkDoc, parseInk, encodeParsed } from "./inkDoc";

const ink = (strokes: string[], h = 400) =>
	`{"v":1,"id":"a1","space":"nb","w":1000,"h":${h},"q":10,"strokes":[${strokes.length ? `\n${strokes.join(",\n")}\n` : ""}]}\n`;
const s = (id: string) => `{"id":"${id}","t":"pen","c":0,"s":2,"p":[1,2,128,3,4,5]}`;

describe("inkDoc", () => {
	it("kodiert byte-genau wie encodeInk", () => {
		const t = ink([s("x"), s("y")]);
		expect(encodeParsed(parseInk(t))).toBe(t);
		expect(encodeParsed(parseInk(ink([])))).toBe(ink([]));
	});
	it("gleichzeitiges Zeichnen auf zwei Geräten verliert nichts", () => {
		const base = ink([s("a")]);
		const d1 = new Y.Doc();
		applyInkFile(d1, base, undefined);
		const d2 = new Y.Doc();
		Y.applyUpdate(d2, Y.encodeStateAsUpdate(d1));
		applyInkFile(d1, ink([s("a"), s("b")]), base);
		applyInkFile(d2, ink([s("a"), s("c")], 600), base);
		Y.applyUpdate(d1, Y.encodeStateAsUpdate(d2));
		Y.applyUpdate(d2, Y.encodeStateAsUpdate(d1));
		const r1 = parseInk(encodeInkDoc(d1)!);
		expect(new Set(r1.order)).toEqual(new Set(["a", "b", "c"]));
		expect(encodeInkDoc(d1)).toBe(encodeInkDoc(d2));
		expect(r1.head.h).toBe(600);
	});
	it("Radieren auf einem Gerät löscht überall", () => {
		const base = ink([s("a"), s("b")]);
		const d = new Y.Doc();
		applyInkFile(d, base, undefined);
		applyInkFile(d, ink([s("b")]), base);
		expect(parseInk(encodeInkDoc(d)!).order).toEqual(["b"]);
	});
	it("ohne base wird nie gelöscht", () => {
		const d = new Y.Doc();
		applyInkFile(d, ink([s("a"), s("b")]), undefined);
		applyInkFile(d, ink([s("c")]), undefined);
		expect(parseInk(encodeInkDoc(d)!).order).toEqual(["a", "b", "c"]);
	});
	it("Schnellpfad für angehängte Striche und Fehler bei defektem JSON", () => {
		const base = ink([s("a"), s("b")]);
		const d = new Y.Doc();
		applyInkFile(d, base, undefined);
		applyInkFile(d, ink([s("a"), s("b"), s("c"), s("d")]), base);
		expect(parseInk(encodeInkDoc(d)!).order).toEqual(["a", "b", "c", "d"]);
		expect(() => applyInkFile(d, base.slice(0, -4) + ',\n{"id":"broken"\n]}\n', base)).toThrow();
	});

	it("Loch verschmilzt zwei Striche: Datei wird abgelehnt, nichts gelöscht", () => {
		const long = (id: string) => `{"id":"${id}","t":"pen","c":0,"s":2,"p":[1,2,128,3,4,5,6,7,8]}`;
		const base = ink([long("a"), long("b"), long("c")]);
		const d = new Y.Doc();
		applyInkFile(d, base, undefined);
		const cut = (from: number, to: number) => base.slice(0, from) + base.slice(to);
		const [a, b] = [base.indexOf('{"id":"a"'), base.indexOf('{"id":"b"')];
		const damaged = {
			"kaputte Zeile, sieht aus wie ein Strich": cut(a + 25, b + 9),
			"gültiger Strich aus zwei Hälften": cut(a + 38, b + 40),
			"doppelte Schlüssel, zweite Kennung gewinnt": cut(a + 10, b + 1),
			"Komma zwischen zwei Strichen fehlt": cut(b - 2, base.indexOf('{"id":"c"') - 1),
		};
		for (const [name, text] of Object.entries(damaged)) {
			expect(() => applyInkFile(d, text, base), name).toThrow();
			expect(encodeInkDoc(d), name).toBe(base);
		}
	});
	it("anders formatierte Datei mit radiertem Strich wird weiter übernommen", () => {
		const base = ink([s("a"), s("b"), s("c")]);
		for (const text of [JSON.stringify(JSON.parse(ink([s("a"), s("c")])), null, 2), ink([s("a"), s("c")]).replace(/\n/g, "\r\n")]) {
			const d = new Y.Doc();
			applyInkFile(d, base, undefined);
			applyInkFile(d, text, base);
			expect(encodeInkDoc(d)).toBe(ink([s("a"), s("c")]));
		}
	});
	it("andere Schreibweise unveränderter Striche ist keine Beschädigung", () => {
		const base = ink([s("a"), s("b"), s("c")]);
		const other = [
			`{"id":"a","p":[1.0,2,128,3e0,4,5],"s":2.0,"c":0,"t":"pen"}`,
			`{"id":"a","t":"pen","c":0,"s":2,"p":[1,2,128,3,4,5],"sp":0,"sh":false}`,
			`{"id":"a", "t":"pen", "c":0, "s":2, "p":[1, 2, 128, 3, 4, 5]}`,
			`{"t":"pen","c":0,"s":2,"p":[1,2,128,3,4,5],"id":"a"}`,
		];
		for (const line of other) {
			const d = new Y.Doc();
			applyInkFile(d, base, undefined);
			// „b“ radiert, „neu“ in derselben fremden Schreibweise dazu
			applyInkFile(d, ink([line, s("c"), line.replace('"id":"a"', '"id":"neu"').replace(/128/, "99.0")]), base);
			expect(parseInk(encodeInkDoc(d)!).order).toEqual(["a", "c", "neu"]);
		}
		// Umgekehrt: Grundlage in fremder Schreibweise
		const d = new Y.Doc();
		const foreign = ink([other[1], s("b"), s("c")]);
		applyInkFile(d, foreign, undefined);
		applyInkFile(d, ink([s("a"), s("c")]), foreign);
		expect(parseInk(encodeInkDoc(d)!).order).toEqual(["a", "c"]);
	});
	it("geänderter Inhalt oder doppelte Schlüssel in fremder Schreibweise bleiben eine Beschädigung", () => {
		const base = ink([s("a"), s("b"), s("c")]);
		const d = new Y.Doc();
		applyInkFile(d, base, undefined);
		for (const line of [`{"id":"a","p":[1,2,128,3,45],"s":2,"c":0,"t":"pen"}`, `{"id":"neu","t":"pen","c":0,"s":2,"p":[7],"t":"pen","c":1,"s":2,"p":[8]}`]) {
			for (const text of [ink([line, s("c")]), ink([line, s("c")]).replace(/\n/g, "\n\n  ")]) {
				expect(() => applyInkFile(d, text, base)).toThrow();
				expect(encodeInkDoc(d)).toBe(base);
			}
		}
	});
	it("3000 Striche auf einmal verschoben: schnell genug", () => {
		const long = (id: string, i: number) => `{"id":"${id}","t":"pen","c":0,"s":2,"p":[${i}${",1,-2,3".repeat(100)}]}`;
		const lines = Array.from({ length: 3000 }, (_, i) => long(`a${i}`, i));
		const base = ink(lines);
		const next = ink(lines.map((_, i) => long(`b${i}`, i + 5000)));
		const d = new Y.Doc();
		applyInkFile(d, base, undefined);
		const t = performance.now();
		applyInkFile(d, next, base);
		const ms = performance.now() - t;
		expect(encodeInkDoc(d)).toBe(next);
		expect(ms).toBeLessThan(1000); // großzügig für ausgelastete Rechner
	});

	describe("Zufall", () => {
		let seed = 3;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		const used = new Set<string>();
		const stroke = (): string => {
			const id = Array.from({ length: 4 }, () => "0123456789abcdefghijklmnopqrstuvwxyz"[rnd(36)]).join("");
			if (used.has(id)) return stroke();
			used.add(id);
			return `{"id":"${id}","t":"pen","c":${rnd(4)},"s":2,"p":[${Array.from({ length: 3 * (1 + rnd(6)) }, () => rnd(99) - 40).join(",")}]${rnd(4) ? "" : ',"sp":1'}}`;
		};
		const start = () => {
			used.clear();
			const lines = Array.from({ length: 2 + rnd(12) }, stroke);
			const base = ink(lines);
			const d = new Y.Doc();
			applyInkFile(d, base, undefined);
			return { lines, base, d };
		};
		/** Wendet die beschädigte Datei an und gibt zurück, ob dabei Striche verschwunden sind. */
		const lost = (d: Y.Doc, text: string, base: string, lines: string[]) => {
			let threw = false;
			try {
				applyInkFile(d, text, base);
			} catch {
				threw = true;
			}
			const now = encodeInkDoc(d)!;
			if (threw) expect(now).toBe(base);
			return { threw, lost: lines.some((l) => !now.includes(l)) };
		};

		/** Schneidet ein zufälliges Stück heraus; jedes zweite endet an einer passenden Stelle (sonst ist das JSON fast immer kaputt). */
		const hole = (text: string) => {
			const from = rnd(text.length);
			const same = text.indexOf(text.slice(from, from + 1 + rnd(3)), from + 1 + rnd(200));
			return text.slice(0, from) + text.slice(rnd(2) && same > 0 ? same : from + 1 + rnd(200));
		};
		/** Genau ganze Striche herausgeschnitten ist dieselbe Datei wie nach dem Radieren: nicht unterscheidbar. */
		const likeErased = (text: string, lines: string[]) => {
			const kept = ink(lines.filter((l) => text.includes(l)));
			return text.slice(text.indexOf("[")).trimEnd() === kept.slice(kept.indexOf("[")).trimEnd();
		};

		it("ein Loch an beliebiger Stelle: nie gelöschte Striche", () => {
			let rejected = 0;
			for (let r = 0; r < 20_000; r++) {
				const { lines, base, d } = start();
				const text = hole(base);
				const res = lost(d, text, base, lines);
				if (res.threw) rejected++;
				if (res.lost) expect(likeErased(text, lines), text).toBe(true);
			}
			expect(rejected).toBeGreaterThan(10_000);
		}, 30_000);
		it("mehrere Löcher: höchstens in seltenen Einzelfällen nicht erkennbar", () => {
			let missed = 0;
			for (let r = 0; r < 20_000; r++) {
				const { lines, base, d } = start();
				const text = hole(r % 2 ? hole(base) : hole(hole(base)));
				if (lost(d, text, base, lines).lost && !likeErased(text, lines)) missed++;
			}
			expect(missed).toBeLessThan(10);
		}, 30_000);
		it("am Ende abgeschnitten: abgelehnt, nichts gelöscht", () => {
			for (let r = 0; r < 3000; r++) {
				const { lines, base, d } = start();
				expect(lost(d, base.slice(0, rnd(base.length - 1)), base, lines)).toEqual({ threw: true, lost: false });
			}
		});
		it("radieren und zeichnen gemischt: Ergebnis entspricht der Datei", () => {
			for (let r = 0; r < 3000; r++) {
				const { lines, base, d } = start();
				const next = lines.filter(() => rnd(4)).concat(Array.from({ length: rnd(3) }, stroke));
				applyInkFile(d, ink(next), base);
				expect(encodeInkDoc(d)).toBe(ink(next));
			}
		});
	});
});
