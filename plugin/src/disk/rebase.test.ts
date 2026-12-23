import { describe, expect, it } from "vitest";
import { applyEdits, merge3, rebaseEdits } from "./rebase";

describe("merge3", () => {
	it("übernimmt Änderungen beider Seiten an verschiedenen Stellen", () => {
		const base = "Zeile eins\nZeile zwei\nZeile drei\n";
		const mine = "Zeile EINS\nZeile zwei\nZeile drei\n";
		const theirs = "Zeile eins\nZeile zwei\nZeile drei\nZeile vier\n";
		expect(merge3(base, mine, theirs)).toBe("Zeile EINS\nZeile zwei\nZeile drei\nZeile vier\n");
	});
	it("Einfügung an derselben Stelle: beide bleiben", () => {
		// Ohne Leerzeichen dazwischen entstünde ein neues Wort → beide Fassungen als Zeile
		expect(merge3("ab", "aXb", "aYb")).toBe("aXb\naYb");
		expect(merge3("Hallo", "Hallo Anna", "Hallo Bert")).toBe("Hallo Anna Bert");
	});
	it("gelöschter Bereich + Änderung darin: kein Absturz, Löschung bleibt", () => {
		const r = merge3("hallo schöne welt", "hallo welt", "hallo sehr schöne welt");
		expect(r).toContain("hallo");
		expect(r).toContain("welt");
	});
	it("triviale Fälle", () => {
		expect(merge3("a", "a", "b")).toBe("b");
		expect(merge3("a", "b", "a")).toBe("b");
		expect(merge3("", "neu", "")).toBe("neu");
	});
	it("Umlaute und Emojis", () => {
		expect(merge3("Äpfel 🍎", "Äpfel 🍎 und Birnen", "Grüne Äpfel 🍎")).toBe("Grüne Äpfel 🍎 und Birnen");
	});
	it("große mehrzeilige Texte mit vielen verteilten Änderungen", () => {
		const lines = Array.from({ length: 400 }, (_, i) => `Zeile ${String(i).padStart(3, "0")}: Inhalt der Notiz.`);
		const base = lines.join("\n");
		const mine = lines.map((l, i) => (i % 10 === 0 ? l + " [A]" : i % 37 === 0 ? "" : l)).join("\n");
		const theirs = lines.map((l, i) => (i % 10 === 5 ? l + " [B]" : l)).join("\n");
		const merged = merge3(base, mine, theirs);
		expect(merged).toContain("Zeile 000: Inhalt der Notiz. [A]");
		expect(merged).toContain("Zeile 005: Inhalt der Notiz. [B]");
		expect(merged).toContain("Zeile 390: Inhalt der Notiz. [A]");
		expect(merged).toContain("Zeile 395: Inhalt der Notiz. [B]");
		expect(merged).not.toContain("Zeile 037: Inhalt der Notiz.");
	});
	describe("beide Seiten enthalten dieselbe Einfügung (veraltete Grundlage)", () => {
		it("Vorfall vom 12.11.: kein verschachtelter, doppelter Text", () => {
			expect(merge3("# T\n \n", "# T\nSo geht's:\n", "# T\nSo geht's:\nx")).toBe("# T\nSo geht's:\nx");
			expect(merge3("- \n", "- So geht's:\n", "- So geht's: a\n")).toBe("- So geht's: a\n");
			expect(merge3("", "So geht's:", "So geht's: a")).toBe("So geht's: a");
		});
		it("Datei ist ein früherer Stand des Docs → Doc bleibt", () => {
			const base = "# Titel\n\nErster Absatz mit Text.\n";
			const full = base + "Ein neuer Satz, Zeichen für Zeichen getippt.\n";
			for (let i = base.length; i <= full.length; i++) for (let j = i; j <= full.length; j++) expect(merge3(base, full.slice(0, i), full.slice(0, j))).toBe(full.slice(0, j));
		});
		it("gemeinsame Einfügung und je eine eigene Änderung an anderer Stelle", () => {
			expect(merge3("eins\nzwei\ndrei\n", "EINS\nzwei\nneu dabei\ndrei\n", "eins\nzwei\nneu dabei\ndrei\nvier\n")).toBe("EINS\nzwei\nneu dabei\ndrei\nvier\n");
		});
	});
	it("unabhängige Listenpunkte an derselben Stelle bleiben beide ganz", () => {
		const r = merge3("Liste\n", "Liste\n- [ ] Milch\n", "Liste\n- [ ] Eier\n");
		expect(r).toContain("- [ ] Milch\n");
		expect(r).toContain("- [ ] Eier\n");
	});
	it("Zufallstest: verschiedene Einfügungen gehen nie verloren", () => {
		let seed = 7;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		const words = ["eins ", "zwei ", "drei ", "- [ ] ", "\n", "und "];
		for (let k = 0; k < 3000; k++) {
			const base = Array.from({ length: 2 + rnd(12) }, () => words[rnd(words.length)]).join("");
			const put = (t: string, w: string) => {
				const p = rnd(t.length + 1);
				return t.slice(0, p) + w + t.slice(p);
			};
			const r = merge3(base, put(base, "<MEINS>"), put(base, "{DEINS}"));
			for (const w of ["<MEINS>", "{DEINS}"]) expect(r.split(w).length, JSON.stringify({ base, r })).toBe(2);
			// Beide an dieselbe Stelle getippt → zwei Zeilen, sonst nichts Zusätzliches
			if (r.length !== base.length + 14) expect(r.split("\n").length, JSON.stringify({ base, r })).toBe(base.split("\n").length + 1);
		}
	});
});

/** Beide Richtungen; `lines` müssen als ganze Zeilen genau so oft im Ergebnis stehen. */
function both(base: string, a: string, b: string, lines: Record<string, number>) {
	for (const [m, t] of [
		[a, b],
		[b, a],
	]) {
		const r = merge3(base, m, t);
		for (const [l, n] of Object.entries(lines)) expect(r.split(/\r?\n/).filter((x) => x === l).length, JSON.stringify({ l, r })).toBe(n);
		const all = new Set([base, a, b].flatMap((x) => x.split(/\r?\n/)));
		for (const l of r.split(/\r?\n/)) expect(all.has(l), JSON.stringify({ fremd: l, r })).toBe(true);
	}
}

describe("Zeilen werden weder vermischt noch verloren", () => {
	it("ähnliche Zeilen an derselben Stelle bleiben beide ganz", () => {
		both("# Log\n", "# Log\n2026-11-12 10:15 Anruf von Kunde Schmidt", "# Log\n2026-11-12 14:30 Anruf von Kunde Schmidt", {
			"2026-11-12 10:15 Anruf von Kunde Schmidt": 1,
			"2026-11-12 14:30 Anruf von Kunde Schmidt": 1,
		});
		const head = "| Artikel | Preis | Stand | da |\n| --- | --- | --- | --- |\n";
		const eins = "| Produkt eins | 100 Euro | offen | ja |";
		const zwei = "| Produkt zwei | 200 Euro | offen | ja |";
		both(head, head + eins + "\n", head + zwei + "\n", { [eins]: 1, [zwei]: 1 });
		both("", head + eins + "\n", head + zwei + "\n", { [eins]: 1, [zwei]: 1, "| --- | --- | --- | --- |": 1 });
	});
	it("gleiche Zeile an verschiedenen Stellen eingefügt: beide bleiben", () => {
		expect(merge3("if (a) {\n}\nif (b) {\n}\n", "if (a) {\n\treturn null;\n}\nif (b) {\n}\n", "if (a) {\n}\nif (b) {\n\treturn null;\n}\n")).toBe(
			"if (a) {\n\treturn null;\n}\nif (b) {\n\treturn null;\n}\n",
		);
		expect(merge3("- a\n- b\n", "- Milch\n- a\n- b\n", "- a\n- Milch\n- b\n")).toBe("- Milch\n- a\n- Milch\n- b\n");
		expect(merge3("- [ ] Milch\n- [ ] Eier\n}\n\n", "- [ ] Milch\n- [ ] Milch\n- [ ] Eier\n}\n\n", "- [ ] Milch\n- [ ] Eier\n}\n- [ ] Eier\n\n")).toBe(
			"- [ ] Milch\n- [ ] Milch\n- [ ] Eier\n}\n- [ ] Eier\n\n",
		);
	});
	it("Löschen verschluckt keine fremden Einfügungen", () => {
		both("A\nalt eins\nalt zwei\nB\n", "A\nB\n", "A\nalt eins\nNEU WICHTIG\nalt zwei\nB\n", { A: 1, B: 1, "NEU WICHTIG": 1, "alt eins": 0, "alt zwei": 0 });
		both("eins\nzwei zwei zwei\ndrei\nvier\n", "eins\ndrei\nvier\n", "eins\ndrei\nvier\nzwei zwei zwei\n", { eins: 1, drei: 1, vier: 1, "zwei zwei zwei": 1 });
		// Eine löscht die Zeile, der andere schreibt darin weiter → das Geschriebene bleibt
		both("A\nalter Satz hier\nB\n", "A\nB\n", "A\nalter Satz hier und mehr\nB\n", { "alter Satz hier und mehr": 1 });
	});
	it("dieselbe Zeile gleichzeitig geändert", () => {
		expect(merge3("- [ ] Milch kaufen\n", "- [x] Milch kaufen\n", "- [ ] Milch kaufen und Eier\n")).toBe("- [x] Milch kaufen und Eier\n");
		expect(merge3("Das ist ein Satz.\n", "Das hier ist ein Satz.\n", "Das ist ein langer Satz.\n")).toBe("Das hier ist ein langer Satz.\n");
		both("Preis 100 Euro\n", "Preis 200 Euro\n", "Preis 150 Euro\n", { "Preis 200 Euro": 1, "Preis 150 Euro": 1 });
		// Zeile durch eine ähnliche ersetzt, der andere ändert sie: nicht mischen
		both("- 10:15 Anruf von Schmidt\n", "- 14:30 Anruf von Meier\n", "- 10:15 Anruf von Schmidt wegen Rechnung\n", {
			"- 14:30 Anruf von Meier": 1,
			"- 10:15 Anruf von Schmidt wegen Rechnung": 1,
		});
		both("- \n", "- Milch\n", "- Eier\n", { "- Milch": 1, "- Eier": 1 });
	});
	it("Codeblöcke und Callouts bleiben am Stück", () => {
		expect(merge3("x\n", "x\n```js\nfoo\n```\n", "x\n```js\nbar\n```\n")).toBe("x\n```js\nfoo\n```\n```js\nbar\n```\n");
		expect(merge3("x\n", "x\n> [!note]\n> foo\n", "x\n> [!note]\n> bar\n")).toBe("x\n> [!note]\n> foo\n> [!note]\n> bar\n");
	});
	it("CRLF und fehlender Umbruch am Ende", () => {
		expect(merge3("a\r\nb", "a\r\nb\r\nc", "a\r\nb\r\nd")).toBe("a\r\nb\r\nc\r\nd");
		expect(merge3("a\nb", "a\nb\nc", "a\nb\n")).toBe("a\nb\nc");
		expect(merge3("a\nb\n", "a\r\nb\r\n", "a\nb\nc\n")).toBe("a\r\nb\r\nc\r\n");
		expect(merge3("", "foo", "bar")).toBe("foo\nbar");
	});
	it("Emojis werden nie zerteilt", () => {
		both("😀\n", "😁\n", "😂\n", { "😁": 1, "😂": 1 });
		expect(merge3("a 👍 b", "a 👍🏽 b", "a 👍 b 👎")).toBe("a 👍🏽 b 👎");
		for (const e of rebaseEdits("x 😀 y\n", "x 😁 y\n", "x 😀 y\nz\n")) expect(e.insert).not.toMatch(/^[\udc00-\udfff]|[\ud800-\udbff]$/);
	});
});

describe("Felder und Zahlen", () => {
	it("Werte im selben leeren Feld bleiben in zwei Zeilen", () => {
		for (const [pre, post] of [["Preis: ", ""], ["- Tel: ", ""], ["| Preis | ", " |"], ["Mit [[", "]] reden"], ["Preis:", ""], ["Preis: ", " "]])
			for (const [a, b] of [["100", "200"], ["Anna", "Bert"], ["100 ", "200 "], ["Anna ", "Bert "], [" 100", " 200"], ["5 €", "7 €"]]) {
				both(`${pre}${post}\n`, `${pre}${a}${post}\n`, `${pre}${b}${post}\n`, { [`${pre}${a}${post}`]: 1, [`${pre}${b}${post}`]: 1 });
			}
		both("| Preis |  |\n", "| Preis |100  |\n", "| Preis | 200 |\n", { "| Preis |100  |": 1, "| Preis | 200 |": 1 });
		expect(merge3("| A |  |  |\n", "| A | 100 |  |\n", "| A |  | 200 |\n")).toBe("| A | 100 | 200 |\n");
	});
	it("zwei neue Spalten: beide Kopfzeilen bleiben, die Tabelle bleibt gültig", () => {
		const sep = "| --- | --- | --- |\n";
		expect(merge3("| A | B |\n| --- | --- |\n", `| A | B | C |\n${sep}`, `| A | B | D |\n${sep}`)).toBe(`| A | B | C |\n| A | B | D |\n${sep}`);
	});
	it("Zahlen stehen nie nebeneinander, längere Zahlen sind kein Weitertippen", () => {
		both("Preis:\n", "Preis: 100\n", "Preis: 200\n", { "Preis: 100": 1, "Preis: 200": 1 });
		for (const [a, b] of [["Raum 1", "Raum 12"], ["Kosten: 5", "Kosten: 50"], ["Kosten: 5", "Kosten: 5,50"]])
			for (const pre of ["", "x\n", "Raum\n", "Kosten: \n"]) both(pre, `${pre}${a}\n`, `${pre}${b}\n`, { [a]: 1, [b]: 1 });
		both("Kosten: \n", "Kosten: 5\n", "Kosten: 50\n", { "Kosten: 5": 1, "Kosten: 50": 1 });
		expect(merge3("", "So", "So geht's:")).toBe("So geht's:");
		expect(merge3("x\n", "x\nRaum 1\n", "x\nRaum 1 im Keller\n")).toBe("x\nRaum 1 im Keller\n");
	});
});

describe("Frontmatter", () => {
	const fm = (inner: string, body = "T\n") => `---\n${inner}---\n${body}`;
	const m3 = (b: string, m: string, t: string) => merge3(fm(b), fm(m), fm(t));
	it("widersprüchlicher Wert: nur theirs, Text darunter wird normal zusammengeführt", () => {
		expect(m3("updated: 2026-01-01\n", "updated: 2026-01-02\n", "updated: 2026-01-03\n")).toBe(fm("updated: 2026-01-03\n"));
		expect(merge3(fm("n: 1\n", "a\nb\n"), fm("n: 2\n", "a\nM\nb\n"), fm("n: 3\n", "a\nb\nT\n"))).toBe(fm("n: 3\n", "a\nM\nb\nT\n"));
	});
	it("neue Schlüssel beider Seiten bleiben, gleiche stehen einmal da", () => {
		expect(m3("a: 1\n", "a: 1\nm: 1\nx: 5\n", "a: 1\nt: 1\nx: 6\n")).toBe(fm("a: 1\nm: 1\nt: 1\nx: 6\n"));
		expect(m3("a: 1\nb: 1\n", "b: 2\n", "a: 1\nb: 1\nc: 3\n")).toBe(fm("b: 2\nc: 3\n"));
	});
	it("Listen werden vereinigt", () => {
		expect(m3("tags:\n  - a\n  - b\n", "tags:\n  - b\n  - m\n", "tags:\n  - a\n  - b\n  - t\n")).toBe(fm("tags:\n  - b\n  - t\n  - m\n"));
		expect(m3("tags: [a]\n", "tags: [a, m]\n", "tags: [a, t]\n")).toBe(fm("tags: [a, t, m]\n"));
		expect(m3('l: ["[[A]]"]\n', 'l: ["[[A]]", "[[M, x]]"]\n', 'l: ["[[A]]", "[[T]]"]\n')).toBe(fm('l: ["[[A]]", "[[T]]", "[[M, x]]"]\n'));
		expect(m3("tags:\n", "tags:\n  - m\n", "tags:\n  - t\n")).toBe(fm("tags:\n  - t\n  - m\n"));
	});
	it("mehrzeilige Werte bleiben ganz", () => {
		expect(m3("d: |\n  eins\n  zwei\n", "d: |\n  EINS\n  zwei\n", "d: |\n  eins\n  ZWEI\n  drei\n")).toBe(fm("d: |\n  eins\n  ZWEI\n  drei\n"));
	});
	it("beide legen es neu an: ein gemeinsamer Block", () => {
		expect(merge3("T\n", fm("a: 1\nx: 1\n"), fm("b: 2\nx: 2\n"))).toBe(fm("a: 1\nb: 2\nx: 2\n"));
		expect(merge3("", "---\na: 1\n---\nText\n", "---\nb: 2\n---")).toBe("---\na: 1\nb: 2\n---\nText\n");
	});
	it("CRLF bleibt; Trennlinien weiter unten sind kein Frontmatter", () => {
		const crlf = (s: string) => s.replace(/\n/g, "\r\n");
		expect(merge3(crlf(fm("a: 1\n")), crlf(fm("a: 2\nm: 1\n")), crlf(fm("a: 3\n")))).toBe(crlf(fm("a: 3\nm: 1\n")));
		both("T\n---\na: 1\n---\n", "T\n---\na: 2\n---\n", "T\n---\na: 3\n---\n", { "a: 2": 1, "a: 3": 1 });
	});
});

describe("veraltete Grundlage", () => {
	const grow = (base: string, a: string, b: string) => {
		expect(merge3(base, a, b)).toBe(b);
		expect(merge3(base, b, a)).toBe(b);
	};
	it("Callout, Liste, Tabelle und Klammern halb getippt", () => {
		grow("x\n", "x\n> [!q\n", "x\n> [!question]\n> Text\n");
		grow("x\n\ny\n", "x\n\n- [ ] Mil\n\ny\n", "x\n\n- [ ] Milch\n- [ ] Eier\n\ny\n");
		grow("x\n", "x\n| A | B |\n| --- | --- |\n", "x\n| A | B |\n| --- | --- |\n| 1 | 2 |\n");
		grow("x\n", "x\n[[So]]\n", "x\n[[So geht's]]\n");
		grow("x\r\n", "x\r\nSo\r\n", "x\r\nSo geht's:\r\n- a\r\n");
	});
	it("beide haben nach der gemeinsamen Einfügung weitergeschrieben", () => {
		expect(merge3("# T\n", "# T\nGemeinsam\nvon mir\n", "# T\nGemeinsam\nvon dir\n")).toBe("# T\nGemeinsam\nvon mir\nvon dir\n");
	});
});

describe("Bearbeitungen", () => {
	it("bleiben klein und ändern nur die betroffene Stelle", () => {
		const base = Array.from({ length: 50 }, (_, i) => `Zeile ${i} mit Text`);
		const mine = base.with(10, "Zeile 10 mit viel Text").toSpliced(30, 1).join("\n");
		const theirs = base.with(40, "ganz neu").join("\n");
		const edits = rebaseEdits(base.join("\n"), mine, theirs);
		expect(edits.length).toBe(2);
		expect(edits.map((e) => e.insert).join("")).toBe("viel ");
		expect(edits.reduce((n, e) => n + e.to - e.from, 0)).toBe("Zeile 30 mit Text\n".length);
	});
	it("große und völlig verschiedene Texte blockieren nicht", () => {
		const noise = (n: number, o: number) => Array.from({ length: n }, (_, i) => String.fromCharCode(o + ((i * i * 31 + i) % 997))).join("");
		const big = Array.from({ length: 40000 }, (_, i) => `Zeile ${i} mit etwas Text darin ${(i * 7919) % 1000} und noch mehr`);
		const t = performance.now();
		merge3(noise(15000, 300), noise(15000, 2000), noise(15000, 4000));
		merge3(big.join("\n"), big.map((l, i) => (i % 40 ? l : l + " M")).join("\n"), big.map((l, i) => (i % 50 ? l : "T " + l)).join("\n"));
		expect(performance.now() - t).toBeLessThan(3000);
	});
});

// Eigenschaften mit festem Seed; mehr Fälle: TANDEM_FUZZ=50000 npx vitest run src/disk/rebase.test.ts
describe("Eigenschaften", () => {
	const N = Number(process.env.TANDEM_FUZZ ?? 1500);
	const POOL = ["", "", "- a", "- [ ] Milch", "- [ ] Eier", "}", "\treturn null;", "| a | b |", "| --- | --- |", "```", "> [!note]", "> Text", "Hallo Welt", "👍 ok"];

	/** Je Fall eigener Zufall, damit ein Fehler einzeln nachstellbar ist. */
	function world(k: number, repeated: boolean) {
		let seed = k * 7919 + 17;
		for (let i = 0; i < 3; i++) seed = (seed * 48271) % 2147483647;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		let count = 0;
		const line = () => (repeated ? POOL[rnd(POOL.length)] : `${["-", "Zeile", "|", "👍"][rnd(4)]} w${++count}x${["", " und Text", " |"][rnd(3)]}`);
		const lines = (n: number) => Array.from({ length: n }, line);
		return { rnd, lines };
	}

	function run(name: string, check: (k: number, repeated: boolean, eol: string) => string | null) {
		for (const repeated of [false, true])
			for (const eol of ["\n", "\r\n"])
				it(`${name} (${repeated ? "wiederholte" : "eindeutige"} Zeilen, ${eol === "\n" ? "LF" : "CRLF"})`, { timeout: 600_000 }, () => {
					const bad: string[] = [];
					for (let k = 0; k < N; k++) {
						const r = check(k, repeated, eol);
						if (r) bad.push(`#${k} ${r}`);
					}
					expect(bad.length, `${bad.length} von ${N}, z. B. ${bad.sort((a, b) => a.length - b.length)[0]}`).toBe(0);
				});
	}

	run("aktuelle Grundlage: nichts verloren, nichts vermischt", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		const base = lines(rnd(9));
		const count = (l: string[], x: string) => l.filter((y) => y === x).length;
		const side = () => {
			const gone = base.map(() => rnd(5) === 0);
			const added: string[] = [];
			const out: string[] = [];
			for (let i = 0; i <= base.length; i++) {
				if (rnd(4) === 0) {
					const ins = lines(1 + rnd(3));
					added.push(...ins);
					out.push(...ins);
				}
				if (i < base.length && !gone[i]) out.push(base[i]);
			}
			return { out, added, deleted: base.filter((_, i) => gone[i]) };
		};
		const m = side();
		const t = side();
		const end = rnd(3) ? eol : "";
		const text = (l: string[]) => (l.length ? l.join(eol) + end : "");
		const [B, M, T] = [text(base), text(m.out), text(t.out)];
		const merged = merge3(B, M, T);
		const r = merged.split(/\r?\n/);
		const fail = (why: string) => JSON.stringify({ why, B, M, T, merged });
		if (eol === "\r\n" && (B + M + T).includes(eol) && /[^\r]\n/.test(merged)) return fail("Umbruch");
		if (applyEdits(T, rebaseEdits(B, M, T)) !== merged && B !== T && B !== M) return fail("Bearbeitungen");
		// Gleicher Text gelöscht und neu eingefügt ist am Text nicht zu erkennen
		const unclear = [...m.deleted, ...t.deleted];
		for (const l of [...m.added, ...t.added]) if (l && !unclear.includes(l) && !r.includes(l)) return fail(`verloren: ${l}`);
		for (const l of r) if (l && ![...base, ...m.out, ...t.out].includes(l)) return fail(`fremd: ${l}`);
		for (const l of new Set(base)) if (l && count(r, l) < count(base, l) - count(m.deleted, l) - count(t.deleted, l)) return fail(`gelöscht: ${l}`);
		if (!repeated) for (const l of new Set(r)) if (l && count(r, l) > 1) return fail(`doppelt: ${l}`);
		return null;
	});

	run("dieselbe Zeile geändert: Wörter beider Seiten bleiben", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		const base = lines(1 + rnd(6));
		const at = rnd(base.length);
		base[at] = "eins zwei drei vier fünf";
		const put = (w: string) => {
			const p = rnd(base[at].length + 1);
			const l = [...base];
			l[at] = l[at].slice(0, p) + w + l[at].slice(p);
			return l.join(eol);
		};
		const B = base.join(eol);
		const [M, T] = [put("<MEINS>"), put("{DEINS}")];
		const r = merge3(B, M, T);
		// Gleiche Stelle: beide Fassungen als eigene Zeile
		const same = M.replace("<MEINS>", "{DEINS}") === T;
		const want = same ? base.toSpliced(at, 0, base[at]).join(eol) : B;
		return r.replace("<MEINS>", "").replace("{DEINS}", "").split(/\r?\n/).join(eol) === want ? null : JSON.stringify({ B, M, T, r });
	});

	run("triviale Fälle", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		const [B, M] = [lines(rnd(9)).join(eol), lines(rnd(9)).join(eol)];
		if (rebaseEdits(B, M, M).length) return JSON.stringify({ why: "mine === theirs", B, M });
		if (applyEdits(M, rebaseEdits(B, B, M)) !== M) return JSON.stringify({ why: "mine === base", B, M });
		if (applyEdits(B, rebaseEdits(B, M, B)) !== M) return JSON.stringify({ why: "theirs === base", B, M });
		return null;
	});

	run("veraltete Grundlage: nichts doppelt", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		const base = lines(rnd(7));
		const at = rnd(base.length + 1);
		const typed = lines(1 + rnd(4));
		if (!typed.some((l) => /\w/.test(l))) return null;
		// Zeichen für Zeichen getippt: zwei Zwischenstände derselben Eingabe
		const text = typed.join(eol) + (at < base.length ? eol : "");
		const cut = [rnd(text.length + 1), rnd(text.length + 1)].sort((a, b) => a - b).map((c) => (/[\r\ud800-\udbff]/.test(text[c - 1] ?? "") ? c - 1 : c));
		// Mitten in einer Zahl bleiben absichtlich beide Zeilen
		while (/^\d\d/.test(text.slice(cut[0] - 1))) cut[0]--;
		const pre = base.slice(0, at).join(eol) + (at ? eol : "");
		const post = (at < base.length ? eol : "") + base.slice(at).join(eol);
		const [A, C] = cut.map((c) => pre + text.slice(0, c) + post);
		const B = pre + post;
		for (const [m, t] of [
			[A, C],
			[C, A],
		]) {
			const r = merge3(B, m, t);
			if (r !== C) return JSON.stringify({ B, m, t, r });
		}
		return null;
	});

	run("veraltete Grundlage, danach an zwei Stellen weitergeschrieben: jede Zeile einmal", (k, repeated, eol) => {
		if (repeated) return null; // Anzahl ist nur bei eindeutigen Zeilen eindeutig
		const { rnd, lines } = world(k, false);
		const base = lines(rnd(7));
		const add = (l: string[], n: number) => l.toSpliced(rnd(l.length + 1), 0, ...lines(n));
		const common = add(base, 1 + rnd(4));
		const [B, M, T] = [base, add(common, 1), add(common, 1)].map((l) => l.join(eol));
		const r = merge3(B, M, T);
		const want = [...new Set([...M.split(eol), ...T.split(eol)])].sort().join();
		return r.split(/\r?\n/).sort().join() === want ? null : JSON.stringify({ B, M, T, r });
	});

	run("leere Felder und Zahlen: beide Werte bleiben als ganze Zeile", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		const [pre, post] = [["Preis: ", ""], ["- Tel: ", ""], ["| Feld | ", " |"], ["siehe [[", "]]"], ["Raum ", ""], ["", ""]][rnd(6)];
		const value = () => (rnd(3) ? String(1 + rnd(300)) : ["Anna", "Bert", "Carla"][rnd(3)]) + ["", "", " "][rnd(3)];
		const [a, b] = [value(), value()];
		if (a.trim() === b.trim()) return null;
		const [head, tail] = [lines(rnd(3)), lines(rnd(3))];
		// Vorhandenes leeres Feld ausgefüllt oder ganze Zeile neu
		const text = (l: string[]) => [...head, ...l, ...tail].join(eol);
		const [m, t] = [pre + a + post, pre + b + post];
		const [B, M, T] = [text(rnd(2) ? [pre + post] : []), text([m]), text([t])];
		const r = merge3(B, M, T).split(/\r?\n/);
		return r.includes(m) && r.includes(t) ? null : JSON.stringify({ B, M, T, r });
	});

	run("Frontmatter: jeder Schlüssel einmal, nichts Eindeutiges verloren", (k, repeated, eol) => {
		const { rnd, lines } = world(k, repeated);
		type FM = Map<string, string | string[]>;
		const KEYS = ["title", "updated", "status", "text", "tags", "aliases"];
		const isList = (key: string) => key === "tags" || key === "aliases";
		const value = (key: string) =>
			isList(key) ? ["a", "b", "c", "d", "e"].filter(() => rnd(2)) : key === "text" ? `|${eol}  Zeile ${rnd(4)}${eol}  Ende ${rnd(4)}` : `2026-01-0${1 + rnd(5)}`;
		const base: FM = new Map(KEYS.filter(() => rnd(2)).map((key) => [key, value(key)]));
		const change = () => {
			const o: FM = new Map(base);
			for (const key of KEYS) if (rnd(3) === 0) rnd(4) ? o.set(key, value(key)) : o.delete(key);
			return o;
		};
		const [m, t] = [change(), change()];
		const body = lines(2);
		const fresh = rnd(4) === 0;
		if (fresh) base.clear();
		const show = (o: FM) =>
			["---", ...[...o].map(([key, v]) => (Array.isArray(v) ? [`${key}:`, ...v.map((x) => `  - ${x}`)].join(eol) : `${key}: ${v}`)), "---", ...body, ""].join(eol);
		const [B, M, T] = [fresh ? [...body, ""].join(eol) : show(base), show(m), show(t)];
		const r = merge3(B, M, T);
		const same = (x: unknown, y: unknown) => JSON.stringify(x) === JSON.stringify(y);
		const want: FM = new Map();
		for (const key of KEYS) {
			const [bv, mv, tv] = [base.get(key), m.get(key), t.get(key)];
			let v = same(mv, bv) ? tv : same(tv, bv) ? mv : (tv ?? mv);
			if (Array.isArray(mv) && Array.isArray(tv) && !same(mv, bv) && !same(tv, bv)) {
				const old = (bv ?? []) as string[];
				v = [...tv.filter((x) => mv.includes(x) || !old.includes(x)), ...mv.filter((x) => !tv.includes(x) && !old.includes(x))];
			}
			if (v !== undefined) want.set(key, v);
		}
		// Reihenfolge der Schlüssel und Listenpunkte ist frei
		const parts = (s: string) => s.split(new RegExp(`${eol}(?=\\S)`));
		const norm = (s: string) => parts(s).map((p) => (/^(tags|aliases):/.test(p) ? p.split(eol).sort().join() : p)).sort().join("\u0000");
		return norm(r) === norm(show(want)) && r.endsWith(body.join(eol) + eol) ? null : JSON.stringify({ B, M, T, r });
	});
});
