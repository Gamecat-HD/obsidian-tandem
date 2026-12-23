import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { applyTextDiff, minimalReplace, smartDiff } from "./diff";

/** Schritte wie im Editor-Sync nacheinander auf ein Y.Text anwenden. */
function apply(text: string, from: number, old: string, neu: string, other?: (t: Y.Text) => void) {
	const doc = new Y.Doc();
	const t = doc.getText("t");
	t.insert(0, text);
	const peer = new Y.Doc();
	Y.applyUpdate(peer, Y.encodeStateAsUpdate(doc));
	const parts = minimalReplace(old, neu);
	doc.transact(() => {
		if (!parts) {
			t.delete(from, old.length);
			t.insert(from, neu);
			return;
		}
		for (const p of parts) {
			if (p.from !== p.to) t.delete(from + p.from, p.to - p.from);
			if (p.insert) t.insert(from + p.from, p.insert);
		}
	});
	if (other) {
		other(peer.getText("t"));
		Y.applyUpdate(doc, Y.encodeStateAsUpdate(peer));
	}
	return { parts, text: t.toString() };
}

describe("minimalReplace", () => {
	const table = "| A | B |\n| --- | --- |\n| eins | zwei |";

	it("unverändertes Neuschreiben ist keine Änderung", () => {
		expect(minimalReplace(table, table)).toEqual([]);
	});

	it("Neuschreiben mit Auffüllen ändert nur die Leerzeichen", () => {
		const neu = "| A    | B    |\n| ---- | ---- |\n| eins | zwei |";
		const r = apply("vor\n" + table + "\nnach", 4, table, neu);
		expect(r.text).toBe("vor\n" + neu + "\nnach");
		expect(r.parts!.every((p) => /^[ -]*$/.test(p.insert))).toBe(true);
	});

	it("gleichzeitige Eingabe eines anderen in der Tabelle bleibt erhalten", () => {
		const start = "vor\n" + table;
		// Der andere tippt in „zwei“, während hier die Tabelle unverändert neu geschrieben wird.
		const r = apply(start, 4, table, table, (t) => t.insert(start.indexOf("zwei") + 4, "X"));
		expect(r.text).toBe("vor\n" + table.replace("zwei", "zweiX"));
	});

	it("ganz anderer Text bleibt ein einfaches Ersetzen", () => {
		expect(minimalReplace("Hallo", "World")).toBeNull();
		expect(apply("xHallox", 1, "Hallo", "World").text).toBe("xWorldx");
	});

	it("Schritte ergeben auch bei Löschen und Einfügen gemischt den neuen Text", () => {
		const old = "Das ist ein langer Satz mit Inhalt";
		const neu = "Das war ein längerer Satz ohne Inhalt!";
		expect(apply(old, 0, old, neu).text).toBe(neu);
	});
});

describe("smartDiff", () => {
	it("ergibt immer beide Texte, auch bei vielen Zeilen, Emojis und gemischten Umbrüchen", () => {
		let seed = 7;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		const line = () => ["", "- Punkt", "Größe 🍎🍏", "👩‍👧 x", `Zeile ${rnd(40)}`, "langer Text ".repeat(rnd(30))][rnd(6)] + ["\n", "\n", "\r\n"][rnd(3)];
		for (let r = 0; r < 60; r++) {
			const a = Array.from({ length: 200 + rnd(400) }, line);
			const b = a.flatMap((l) => (rnd(12) ? [l] : [[], [line()], [l, line()], [l.replace("e", "🍐")]][rnd(4)]));
			const [x, y] = [a.join("") + (r % 2 ? "Ende" : ""), b.join("")];
			const d = smartDiff(x, y);
			expect(d.filter(([op]) => op !== 1).map(([, s]) => s).join("")).toBe(x);
			expect(d.filter(([op]) => op !== -1).map(([, s]) => s).join("")).toBe(y);
		}
	});
	it("mehr verschiedene Zeilen als 16 Bit fassen (Ersatzzeichen-Bereich)", () => {
		const a = Array.from({ length: 60_000 }, (_, i) => `z${i}\n`);
		const b = a.filter((_, i) => i % 5000 !== 1).concat("neu\n");
		const d = smartDiff(a.join(""), b.join(""));
		expect(d.filter(([op]) => op !== 1).map(([, s]) => s).join("")).toBe(a.join(""));
		expect(d.filter(([op]) => op !== -1).map(([, s]) => s).join("")).toBe(b.join(""));
	});

	const check = (x: string, y: string, d = smartDiff(x, y)) => {
		expect(d.filter(([op]) => op !== 1).map(([, s]) => s).join("") === x).toBe(true);
		expect(d.filter(([op]) => op !== -1).map(([, s]) => s).join("") === y).toBe(true);
		// Kein Teil beginnt mit einer hinteren oder endet mit einer vorderen Ersatzpaar-Hälfte.
		expect(d.some(([, s]) => /^[\uDC00-\uDFFF]|[\uD800-\uDBFF]$/.test(s))).toBe(false);
	};
	const table = (rows: string[][], w: number) =>
		["Name", "Wert", "Notiz"].reduce((s, c) => s + ` ${c.padEnd(w)} |`, "|") + `\n|${` ${"-".repeat(w)} |`.repeat(3)}\n` + rows.map((r) => "|" + r.map((c) => ` ${c.padEnd(w)} |`).join("") + "\n").join("");
	const cells = (n: number) => Array.from({ length: n }, (_, i) => [`Zeile ${i}`, `Wert ${(i * 37) % 11}`, i % 3 ? "ja" : "Größe 🍎"]);

	for (const n of [300, 3000])
		for (const extra of ["gleiche Zeilenzahl", "eine Zeile weg, zwei neu"])
			it(`neue Spaltenbreite bei ${n} Zeilen (${extra}): gleichzeitig Getipptes bleibt in seiner Zelle`, () => {
				const rows = cells(n);
				const from = "vor\n\n" + table(rows, 14) + "\nnach\n";
				const neu = rows.map((r) => [...r]);
				neu[5][2] = "eine deutlich längere Notiz 🍏";
				if (extra !== "gleiche Zeilenzahl") {
					neu.splice(n - 20, 1);
					neu.splice(40, 0, ["Neu A", "1", "x"], ["Neu B", "2", "y"]);
				}
				const to = "vor\n\n" + table(neu, 29) + "\nnach\n";
				check(from, to);
				const doc = new Y.Doc();
				doc.getText("t").insert(0, from);
				const peer = new Y.Doc();
				Y.applyUpdate(peer, Y.encodeStateAsUpdate(doc));
				const row = n >> 1;
				const theirs = peer.getText("t");
				theirs.insert(from.indexOf(`| Zeile ${row} `) + `| Zeile ${row}`.length, "XYZ");
				applyTextDiff(doc.getText("t"), from, to);
				Y.applyUpdate(doc, Y.encodeStateAsUpdate(peer));
				Y.applyUpdate(peer, Y.encodeStateAsUpdate(doc));
				const got = doc.getText("t").toString();
				expect(peer.getText("t").toString() === got).toBe(true);
				expect(got.replace("XYZ", "") === to).toBe(true);
				expect(got.split("\n").find((l) => l.includes("XYZ"))).toMatch(new RegExp(`^\\| Zeile ${row} *XYZ *\\| Wert`));
			});

	it("große, sehr verschiedene Texte: Ergebnis stimmt, Laufzeit begrenzt", () => {
		let seed = 11;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		const word = () => Array.from({ length: 2 + rnd(8) }, () => "abcdefghijklmnopqrstuvwxyzäöü"[rnd(29)]).join("") + (rnd(50) ? "" : "🍎");
		const lines = (n: number, w = 10) => Array.from({ length: n }, () => Array.from({ length: w }, word).join(" ") + "\n").join("");
		const big = table(cells(20_000), 14);
		const cases: Record<string, [string, string]> = {
			"20000 verschiedene Zeilen": [lines(20_000), lines(20_000)],
			"20000 gegen 15000 verschiedene Zeilen": [lines(20_000), lines(15_000)],
			"Tabelle mit 20000 Zeilen, neue Breite": [big, table(cells(20_000), 22)],
			"20000 Zeilen, jede zweite neu": [big, big.split("\n").map((l, i) => (i % 2 ? l : lines(1).trimEnd())).join("\n")],
			"eine Zeile, 1 MB, alles neu": [lines(1, 150_000), lines(1, 150_000)],
			"250 lange Absätze, alles neu": [lines(250, 500), lines(250, 500)],
			"70000 verschiedene Zeilen": [lines(70_000, 3), lines(70_000, 3)],
		};
		smartDiff(lines(500), lines(500)); // Aufwärmen
		for (const [name, [x, y]] of Object.entries(cases)) {
			const t = performance.now();
			const d = smartDiff(x, y);
			const ms = performance.now() - t;
			check(x, y, d);
			expect(ms, name).toBeLessThan(2000); // großzügig für ausgelastete Rechner
		}
	}, 30_000);

	it("Zufallstexte über alle Stufen: immer exakt, nie halbe Ersatzpaare", () => {
		let seed = 5;
		const rnd = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
		const pool = ["🍎", "🍏", "🍐", "a", "b", " ", "  ", "-", "|", "ä", "wort", "\r"];
		const line = (n: number) => Array.from({ length: rnd(n) }, () => pool[rnd(pool.length)]).join("") + "\n";
		for (let r = 0; r < 150; r++) {
			const a = Array.from({ length: 1 + rnd(r % 3 ? 300 : 4) }, () => line(r % 3 ? 60 : 6000));
			const b = a.flatMap((l) => {
				const k = rnd(8);
				if (k === 0) return [];
				if (k === 1) return [line(60), l];
				const chars = Array.from(l);
				for (let i = rnd(6); i > 0; i--) chars.splice(rnd(chars.length), rnd(3), pool[rnd(pool.length)]);
				return [chars.join("")];
			});
			check(a.join("") + (r % 2 ? "🍎" : ""), b.join("") + (r % 5 ? "" : "🍏"));
		}
	});
});
