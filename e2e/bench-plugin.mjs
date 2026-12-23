// Weitere Leistungsmessungen des Plugins (Ergänzung zu bench.mjs): Start mit großem Vault, Wiederverbinden, große Notiz,
// viele fremde Cursor, Blame, Tabellen, Ordner umbenennen/löschen, offline geänderte Notizen, E2EE, Speicherbedarf.
// Aufruf: node e2e/bench-plugin.mjs <verzögerung_ms_je_richtung> <szenario,…|alle>
//   Papierkorb wie Obsidians Vorgabe (System; schlägt headless fehl und ist dann besonders langsam), sonst TRASH=local
//   NOTES=5000 (warm), KEYS=60, TANDEM_PLUGIN_DIR=… (Vergleich mit anderem Plugin-Build), OUT=datei.json
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { latencyProxy } from "./latency-proxy.mjs";
import { client, CLIENT, cursorTo, idle, isBound, openFile, ROOT, sleep, startServer, waitFor } from "./lib.mjs";

const require = createRequire(join(ROOT, "plugin/package.json"));
const Y = require("yjs");
const awarenessProtocol = require("y-protocols/awareness");
const encoding = require("lib0/encoding");

const DELAY = Number(process.argv[2] ?? 0);
const KEYS = Number(process.env.KEYS ?? 60);
const NOTES = Number(process.env.NOTES ?? 5000);
const LONG = 900_000;
const now = () => performance.timeOrigin + performance.now();
const stats = (xs) => {
	const s = [...xs].sort((a, b) => a - b);
	const q = (p) => +s[Math.min(s.length - 1, Math.floor(p * s.length))].toFixed(2);
	return { n: s.length, median: q(0.5), p95: q(0.95), max: q(1) };
};
const body = (i) => `# Notiz ${i}\n\n${"Lorem ipsum dolor sit amet. ".repeat(20)}\n`;
const name = (i) => `Notiz ${String(i).padStart(4, "0")}.md`;

/** Vault-Vorlage mit `n` Notizen im Ordner „Massen“. */
async function template(n) {
	const dir = await mkdtemp(join(tmpdir(), "tandem-bench-vault-"));
	await mkdir(join(dir, ".obsidian"), { recursive: true });
	await writeFile(join(dir, ".obsidian/app.json"), JSON.stringify({ promptDelete: false, ...(process.env.TRASH ? { trashOption: process.env.TRASH } : {}) }));
	if (n) await mkdir(join(dir, "Massen"));
	for (let i = 0; i < n; i++) await writeFile(join(dir, "Massen", name(i)), body(i));
	return dir;
}

/** Zählt gesendete/empfangene Frames und misst Blockaden des Haupt-Threads (größte Lücke zwischen zwei Makrotasks). */
const instrument = (h) =>
	h.evaluate(() => {
		if (window.__m) return;
		const m = (window.__m = { sent: 0, sentBytes: 0, puts: 0, gap: 0, over50: 0 });
		const send = WebSocket.prototype.send;
		WebSocket.prototype.send = function (d) {
			m.sent++;
			m.sentBytes += d.byteLength ?? d.length;
			return send.call(this, d);
		};
		const put = IDBObjectStore.prototype.put;
		IDBObjectStore.prototype.put = function (...a) {
			m.puts++;
			return put.apply(this, a);
		};
		const ch = new MessageChannel();
		let last = performance.now();
		ch.port1.onmessage = () => {
			const t = performance.now();
			const d = t - last;
			if (d > m.gap) m.gap = d;
			if (d > 50) m.over50 += d - 50;
			last = t;
			ch.port2.postMessage(0);
		};
		ch.port2.postMessage(0);
	});
const reset = (h) => h.evaluate(() => Object.assign(window.__m, { sent: 0, sentBytes: 0, puts: 0, gap: 0, over50: 0 }));
const read = (h) => h.evaluate(() => ({ sent: __m.sent, sentKiB: Math.round(__m.sentBytes / 1024), puts: __m.puts, gapMs: Math.round(__m.gap), blockedMs: Math.round(__m.over50) }));

async function cpu(h) {
	const { metrics } = await h.cdp.send("Performance.getMetrics");
	const g = (n) => metrics.find((m) => m.name === n).value * 1000;
	return { task: g("TaskDuration"), script: g("ScriptDuration"), layout: g("LayoutDuration") + g("RecalcStyleDuration") };
}
async function heapMiB(h) {
	await h.cdp.send("HeapProfiler.collectGarbage");
	return +((await h.evaluate(() => performance.memory.usedJSHeapSize)) / 1048576).toFixed(1);
}

/** Neustart des Plugins (wie App-Start ohne Obsidians eigenen Anteil) bis nichts mehr zu tun ist. */
async function restartTimed(h) {
	await reset(h);
	const ms = await h.evaluate(async () => {
		const p = app.plugins.plugins.tandem;
		await p.shutdown();
		const t0 = performance.now();
		await p.startup();
		const started = performance.now() - t0;
		for (;;) {
			await p.sync.idle();
			if (p.sync.pending === 0) break;
		}
		return { started: Math.round(started), idle: Math.round(performance.now() - t0) };
	});
	return { ...ms, ...(await read(h)) };
}

async function online(h, token, device) {
	const t0 = now();
	await h.evaluate(
		async (t, d) => {
			app.saveLocalStorage("tandem-token", t);
			app.saveLocalStorage("tandem-device", d);
			await app.plugins.plugins.tandem.restart();
		},
		token,
		device,
	);
	return t0;
}

const wrongNotes = (h, n, dir = "Massen", suffix = "") =>
	h.evaluate(
		async (n, dir, suffix, lorem) => {
			let bad = 0;
			for (let i = 0; i < n; i++) {
				const f = app.vault.getFileByPath(`${dir}/Notiz ${String(i).padStart(4, "0")}.md`);
				if (!f || (await app.vault.read(f)) !== `# Notiz ${i}\n\n${lorem}\n${suffix}`) bad++;
			}
			return bad;
		},
		n,
		dir,
		suffix,
		"Lorem ipsum dolor sit amet. ".repeat(20),
	);

/** Tippen bei A, gemessen bis zum Rendern bei B; dazu CPU-Zeit des Renderers von A und B je Taste. */
async function typing(a, b, keys = KEYS) {
	await b.evaluate(() => {
		const cm = app.workspace.activeEditor.editor.cm;
		window.__lens = [];
		window.__mo?.disconnect();
		window.__mo = new MutationObserver(() => window.__lens.push([cm.state.doc.length, performance.timeOrigin + performance.now()]));
		window.__mo.observe(cm.contentDOM, { childList: true, subtree: true, characterData: true });
	});
	for (const h of [a, b]) await h.cdp.send("Performance.enable");
	const lat = [];
	const local = [];
	const [a0, b0] = [await cpu(a), await cpu(b)];
	for (let i = 0; i < keys; i++) {
		const len = await b.evaluate(() => app.workspace.activeEditor.editor.cm.state.doc.length);
		const t0 = now();
		await a.cdp.send("Input.insertText", { text: "x" });
		local.push(now() - t0);
		lat.push((await waitFor(() => b.evaluate((l) => window.__lens.find(([n]) => n > l)?.[1] ?? null, len), { interval: 2, what: `Zeichen ${i}` })) - t0);
		await sleep(40);
	}
	await sleep(2500); // Speichern, Blame & Co. gehören dazu
	const [a1, b1] = [await cpu(a), await cpu(b)];
	const per = (x, y) => +((y.task - x.task) / keys).toFixed(2);
	return { keystroke: stats(lat), localInput: stats(local), cpuPerKeyA: per(a0, a1), cpuPerKeyB: per(b0, b1) };
}

async function openBoth(hs, path) {
	for (const h of hs) {
		await waitFor(() => h.evaluate((p) => !!app.vault.getFileByPath(p), path), { timeout: 60000, what: `${path} bei ${h.user}` });
		await openFile(h, path);
		await waitFor(() => isBound(h, path), { timeout: 30000, what: `${h.user} gekoppelt` });
	}
}

/** Viele Teilnehmer an einem Doc: eine rohe Verbindung, die für `n` clientIDs Awareness schickt. */
async function fakePeers(server, docName, ytextOf, n) {
	const ws = new WebSocket(server.url.replace(/^http/, "ws") + "/ws");
	ws.binaryType = "arraybuffer";
	const frame = (fn) => {
		const e = encoding.createEncoder();
		fn(e);
		ws.send(encoding.toUint8Array(e));
	};
	await new Promise((ok, fail) => ((ws.onopen = ok), (ws.onerror = fail)));
	const doc = new Y.Doc();
	const synced = new Promise((ok) => {
		ws.onmessage = (ev) => {
			const d = require("lib0/decoding");
			const dec = d.createDecoder(new Uint8Array(ev.data));
			const type = d.readVarUint(dec);
			if (type === 1) frame((e) => (encoding.writeVarUint(e, 2), encoding.writeVarString(e, docName), encoding.writeVarUint(e, 0), encoding.writeVarUint8Array(e, Y.encodeStateVector(doc))));
			if (type !== 2) return;
			d.readVarString(dec);
			const sub = d.readVarUint(dec);
			const data = d.readVarUint8Array(dec);
			if (sub === 0) return;
			Y.applyUpdate(doc, data);
			ok();
		};
	});
	frame((e) => (encoding.writeVarUint(e, 0), encoding.writeVarUint(e, 1), encoding.writeVarString(e, server.tokens.carol), encoding.writeVarString(e, "peers"), encoding.writeVarString(e, CLIENT)));
	await synced;
	const text = ytextOf(doc);
	const peers = Array.from({ length: n }, (_, i) => {
		const d = new Y.Doc();
		d.clientID = 1000 + i;
		const aw = new awarenessProtocol.Awareness(d);
		aw.setLocalState({ user: { id: `p${i}`, name: `Person ${i}`, color: "#e5534b", colorLight: "#e5534b33" } });
		return aw;
	});
	let tick = 0;
	const move = () => {
		tick++;
		for (const [i, aw] of peers.entries()) {
			const pos = Y.createRelativePositionFromTypeIndex(text, (i * 37 + tick) % Math.max(1, text.length));
			aw.setLocalStateField("cursor", { anchor: pos, head: pos });
			frame((e) => (encoding.writeVarUint(e, 3), encoding.writeVarString(e, docName), encoding.writeVarUint8Array(e, awarenessProtocol.encodeAwarenessUpdate(aw, [aw.clientID]))));
		}
	};
	move();
	const timer = setInterval(move, 100);
	return () => {
		clearInterval(timer);
		for (const p of peers) p.destroy();
		ws.close();
	};
}

const S = {
	/** Start mit großem, unverändertem Vault; danach Wiederverbinden und Speicherbedarf. */
	async warm(ctx) {
		const tpl = await template(NOTES);
		const a = await ctx.client("alice", { device: "A", vaultTemplate: tpl, login: false });
		await instrument(a);
		const r = { notes: NOTES };
		await reset(a);
		const t0 = await online(a, ctx.server.tokens.alice, "A");
		await idle(a, LONG);
		r.import = { ms: Math.round(now() - t0), ...(await read(a)) };
		await sleep(4500);
		r.heapAfterImportMiB = await heapMiB(a);
		r.secondStart = await restartTimed(a);
		await sleep(4500);
		const warm = [];
		for (let i = 0; i < 5; i++) {
			warm.push(await restartTimed(a));
			await sleep(1000);
		}
		r.warmStart = { idle: stats(warm.map((w) => w.idle)), gap: stats(warm.map((w) => w.gapMs)), blocked: stats(warm.map((w) => w.blockedMs)), frames: warm.at(-1).sent, puts: warm.at(-1).puts };
		const re = [];
		for (let i = 0; i < 5; i++) {
			await reset(a);
			const ms = await a.evaluate(async () => {
				const p = app.plugins.plugins.tandem;
				p.conn.stop();
				await new Promise((ok) => setTimeout(ok, 200));
				const t = performance.now();
				p.conn.start();
				while (p.conn.status !== "online" || !p.sync.scanning) await new Promise((ok) => setTimeout(ok, 1));
				while (p.sync.scanning || p.sync.pending) await p.sync.idle();
				return performance.now() - t;
			});
			re.push({ ms, ...(await read(a)) });
			await sleep(500);
		}
		r.reconnect = { ms: stats(re.map((x) => x.ms)), gap: stats(re.map((x) => x.gapMs)), frames: re.at(-1).sent };
		r.heapWarmMiB = await heapMiB(a);
		r.wrong = await wrongNotes(a, NOTES);
		await rm(tpl, { recursive: true, force: true });
		return r;
	},

	/** Neues Gerät holt 2000 Notizen und startet danach neu (ohne dass sich etwas geändert hätte). */
	async fresh(ctx) {
		const n = Number(process.env.FRESH ?? 2000);
		const tpl = await template(n);
		const a = await ctx.client("alice", { device: "A", vaultTemplate: tpl, login: false });
		await online(a, ctx.server.tokens.alice, "A");
		await idle(a, LONG);
		const c = await ctx.client("carol", { device: "C", vaultTemplate: await template(0), login: false });
		await instrument(c);
		await reset(c);
		const t0 = await online(c, ctx.server.tokens.carol, "C");
		await waitFor(() => c.evaluate((n) => app.vault.getMarkdownFiles().length >= n, n), { timeout: LONG, what: "Notizen bei C" });
		await idle(c, LONG);
		const r = { notes: n, initial: { ms: Math.round(now() - t0), ...(await read(c)) }, heapPeakMiB: +((await c.evaluate(() => performance.memory.usedJSHeapSize)) / 1048576).toFixed(1) };
		await sleep(5000);
		r.heapMiB = await heapMiB(c);
		r.restart = await restartTimed(c);
		r.wrong = await wrongNotes(c, n);
		await rm(tpl, { recursive: true, force: true });
		return r;
	},

	/** Notiz mit 1 MB: tippen, während beide sie offen haben. */
	async big(ctx) {
		const [a, b] = await ctx.pair();
		const line = "Ein ganz normaler Satz mit etwas Text und **fett** darin, damit es echt aussieht.\n";
		await a.evaluate((l) => app.vault.create("Gross.md", "# Gross\n\n" + l.repeat(Math.ceil(1048576 / l.length))).then(() => 0), line);
		await idle(a, LONG);
		await openBoth([a, b], "Gross.md");
		await cursorTo(a, 2);
		await cursorTo(b, 1);
		await sleep(1500);
		return typing(a, b);
	},

	/** 30 fremde Cursor, die sich 10× pro Sekunde bewegen: Last ohne eigenes Zutun, dann Tippen. */
	async cursors(ctx) {
		const [a, b] = await ctx.pair();
		await a.evaluate(() => app.vault.create("Viele.md", "# Viele\n\n" + "Eine Zeile Text für viele Cursor.\n".repeat(200)).then(() => 0));
		await idle(a);
		await openBoth([a, b], "Viele.md");
		const id = await a.evaluate(() => app.plugins.plugins.tandem.sync.index.idForPath("Viele.md"));
		const stop = await fakePeers(ctx.server, `test/${id}`, (d) => d.getText("content"), 30);
		await sleep(1000);
		await a.cdp.send("Performance.enable");
		const c0 = await cpu(a);
		const t0 = now();
		await sleep(5000);
		const c1 = await cpu(a);
		const load = +(((c1.task - c0.task) / (now() - t0)) * 100).toFixed(1);
		await cursorTo(a, 3);
		const r = { loadPercentA: load, ...(await typing(a, b)) };
		stop();
		return r;
	},

	/** Blame an, Notiz mit 3000 Zeilen von zwei Personen. */
	async blame(ctx) {
		const [a, b] = await ctx.pair();
		await a.evaluate(() => app.vault.create("Blame.md", "# Blame\n\n" + "Zeile von Alice mit etwas Text.\n".repeat(3000)).then(() => 0));
		await idle(a);
		await openBoth([a, b], "Blame.md");
		await b.evaluate(() => {
			const cm = app.workspace.activeEditor.editor.cm;
			const changes = [];
			for (let l = 5; l < 3000; l += 3) changes.push({ from: cm.state.doc.line(l).to, insert: " Bob" });
			cm.dispatch({ changes });
		});
		for (const h of [a, b]) await h.evaluate(() => app.plugins.plugins.tandem.setBlame(true));
		await sleep(2500);
		await cursorTo(a, 2);
		return typing(a, b);
	},

	/** Tippen unter einer großen Tabelle (200 Zeilen, Live-Vorschau) mit einem fremden Cursor darin. */
	async table(ctx) {
		const [a, b] = await ctx.pair();
		await a.evaluate(() => app.vault.create("Tabelle.md", "Anfang\n\n| A | B | C |\n| --- | --- | --- |\n" + "| eins | zwei | drei |\n".repeat(200) + "\nEnde\n").then(() => 0));
		await idle(a);
		await openBoth([a, b], "Tabelle.md");
		const id = await a.evaluate(() => app.plugins.plugins.tandem.sync.index.idForPath("Tabelle.md"));
		const stop = await fakePeers(ctx.server, `test/${id}`, (d) => d.getText("content"), 3);
		await cursorTo(a, 0);
		await sleep(1000);
		const r = await typing(a, b);
		stop();
		return r;
	},

	/** Ordner mit 1000 Notizen umbenennen, dann löschen: bis B fertig ist. */
	async folder(ctx) {
		const n = Number(process.env.FOLDER ?? 1000);
		const tpl = await template(n);
		const a = await ctx.client("alice", { device: "A", vaultTemplate: tpl, login: false });
		await online(a, ctx.server.tokens.alice, "A");
		await idle(a, LONG);
		const b = await ctx.client("bob", { device: "B", vaultTemplate: await template(0), login: false });
		await online(b, ctx.server.tokens.bob, "B");
		await waitFor(() => b.evaluate((n) => app.vault.getMarkdownFiles().length >= n, n), { timeout: LONG, what: "Notizen bei B" });
		await idle(b, LONG);
		for (const h of [a, b]) await instrument(h);
		const r = { files: n };
		const step = async (key, act, done) => {
			for (const h of [a, b]) await reset(h);
			const t0 = now();
			await a.evaluate(act);
			await waitFor(() => b.evaluate(done, n), { timeout: LONG, interval: 25, what: key });
			await idle(b, LONG);
			r[key] = { ms: Math.round(now() - t0), a: await read(a), b: await read(b) };
			await sleep(1500);
		};
		await step(
			"rename",
			() => app.vault.rename(app.vault.getFolderByPath("Massen"), "Neu").then(() => 0),
			(n) => app.vault.getMarkdownFiles().filter((f) => f.path.startsWith("Neu/")).length >= n,
		);
		r.wrongAfterRename = await wrongNotes(b, n, "Neu");
		await step(
			"delete",
			() => app.vault.delete(app.vault.getFolderByPath("Neu"), true).then(() => 0),
			() => !app.vault.getMarkdownFiles().some((f) => f.path.startsWith("Neu/")),
		);
		await rm(tpl, { recursive: true, force: true });
		return r;
	},

	/** 100 Notizen offline ändern, verbinden: bis B alle Änderungen auf der Platte hat. */
	async offline(ctx) {
		const n = Number(process.env.OFFLINE ?? 100);
		const tpl = await template(300);
		const a = await ctx.client("alice", { device: "A", vaultTemplate: tpl, login: false });
		await online(a, ctx.server.tokens.alice, "A");
		await idle(a, LONG);
		const b = await ctx.client("bob", { device: "B", vaultTemplate: await template(0), login: false });
		await online(b, ctx.server.tokens.bob, "B");
		await waitFor(() => b.evaluate(() => app.vault.getMarkdownFiles().length >= 300), { timeout: LONG, what: "Notizen bei B" });
		await idle(b, LONG);
		await instrument(a);
		const runs = [];
		const missing = [];
		let suffix = "";
		for (let i = 0; i < 3; i++) {
			await sleep(4000);
			suffix += `offline ${i}\n`;
			await a.evaluate(
				async (n, add) => {
					app.plugins.plugins.tandem.conn.stop();
					for (let i = 0; i < n; i++) await app.vault.process(app.vault.getFileByPath(`Massen/Notiz ${String(i).padStart(4, "0")}.md`), (t) => t + add);
				},
				n,
				`offline ${i}\n`,
			);
			await sleep(5000);
			await idle(a, LONG);
			await b.evaluate(() => {
				window.__mod = new Set();
				window.__modRef ??= app.vault.on("modify", (f) => window.__mod.add(f.path));
			});
			await reset(a);
			const t0 = now();
			await a.evaluate(() => void app.plugins.plugins.tandem.conn.start());
			// Kommt nicht alles an, zählt der Lauf nicht als Zeit, sondern unten als fehlende Notizen.
			const ok = await waitFor(() => b.evaluate((n) => window.__mod.size >= n, n), { timeout: 15000, interval: 10, what: "Änderungen bei B" }).catch(() => false);
			if (ok) runs.push(now() - t0);
			else missing.push(n - (await b.evaluate(() => window.__mod.size)));
			await idle(b, LONG);
			await idle(a, LONG);
		}
		await sleep(500);
		const r = { changed: n, ms: runs.length ? stats(runs) : null, missingPerFailedRun: missing, a: await read(a), wrong: await wrongNotes(b, n, "Massen", suffix) };
		await rm(tpl, { recursive: true, force: true });
		return r;
	},

	/** Einmaliger Vollabgleich nach dem Umstieg (UPGRADE=2000 Notizen, davon 200 mit verpassten Änderungen), dabei wird getippt. */
	async upgrade(ctx) {
		const n = Number(process.env.UPGRADE ?? 2000);
		const tpl = await template(n);
		const a = await ctx.client("alice", { device: "A", vaultTemplate: tpl, login: false });
		await online(a, ctx.server.tokens.alice, "A");
		await idle(a, LONG);
		const b = await ctx.client("bob", { device: "B", vaultTemplate: await template(0), login: false });
		await online(b, ctx.server.tokens.bob, "B");
		await waitFor(() => b.evaluate((n) => app.vault.getMarkdownFiles().length >= n, n), { timeout: LONG, what: "Notizen bei B" });
		await idle(b, LONG);
		await sleep(3000);
		const db = await a.evaluate(async () => {
			const p = app.plugins.plugins.tandem;
			const { dbName } = p.sync.o.store;
			await p.shutdown();
			return dbName;
		});
		await b.evaluate(async () => {
			for (let i = 0; i < 200; i++) await app.vault.process(app.vault.getFileByPath(`Massen/Notiz ${String(i).padStart(4, "0")}.md`), (t) => t + "verpasst\n");
		});
		await sleep(3000);
		await idle(b, LONG);
		const seq = await b.evaluate(() => { const s = app.plugins.plugins.tandem.sync; return s.o.store.getMeta(`seq:${s.o.space}`); });
		await instrument(a);
		await a.evaluate(() => {
			const x = (window.__x = { subs: 0, in: 0, out: 0, frames: 0 });
			const send = WebSocket.prototype.send;
			WebSocket.prototype.send = function (d) {
				if (!this.__seen) {
					this.__seen = true;
					this.addEventListener("message", (e) => (x.frames++, (x.in += e.data.byteLength ?? e.data.length)));
				}
				x.out += d.byteLength ?? d.length;
				return send.call(this, d);
			};
		});
		// Zustand einer alten Version: Nummer vorgerückt, neue Vermerke fehlen
		await a.evaluate(async (seq, name) => {
			const req = (r) => new Promise((ok, fail) => ((r.onsuccess = () => ok(r.result)), (r.onerror = () => fail(r.error))));
			const db = await req(indexedDB.open(name));
			const meta = db.transaction("meta", "readwrite").objectStore("meta");
			for (const k of await req(meta.getAllKeys())) {
				if (k.startsWith("seq:")) await req(meta.put(seq, k));
				if (k.startsWith("recovered:") || k.startsWith("settled:")) await req(meta.delete(k));
			}
			db.close();
			const p = app.plugins.plugins.tandem;
			await p.startup();
			const s = p.sync;
			clearTimeout(s.recoverTimer);
			s.recoverTimer = null;
			const compare = s.docs.compare.bind(s.docs);
			s.docs.compare = (...x) => (window.__x.subs++, compare(...x));
		}, seq, db);
		await idle(a, LONG);
		await openFile(a, "Massen/Notiz 1999.md").catch(() => {});
		await sleep(1500);
		return a.evaluate(async (n) => {
			const s = app.plugins.plugins.tandem.sync;
			const missing = async () => (await Promise.all([...Array(200).keys()].map((i) => app.vault.read(app.vault.getFileByPath(`Massen/Notiz ${String(i).padStart(4, "0")}.md`))))).filter((t) => !t.endsWith("verpasst\n")).length;
			const r = { notes: n, missingBefore: await missing() };
			Object.assign(window.__x, { subs: 0, in: 0, out: 0, frames: 0 });
			Object.assign(window.__m, { sent: 0, puts: 0, gap: 0, over50: 0 });
			const keys = [];
			let on = true;
			const ed = app.workspace.activeEditor?.editor;
			const typing = (async () => {
				while (on) {
					const t = performance.now();
					ed?.replaceRange("x", { line: 0, ch: 0 });
					await new Promise((ok) => requestAnimationFrame(() => setTimeout(ok)));
					keys.push(performance.now() - t);
					await new Promise((ok) => setTimeout(ok, 60));
				}
			})();
			const t0 = performance.now();
			await s.recover();
			r.ms = Math.round(performance.now() - t0);
			on = false;
			await typing;
			await s.idle();
			keys.sort((a, b) => a - b);
			const x = window.__x;
			Object.assign(r, { compares: x.subs, framesOut: window.__m.sent, framesIn: x.frames, kibOut: Math.round(x.out / 1024), kibIn: Math.round(x.in / 1024), puts: window.__m.puts, gapMs: Math.round(window.__m.gap), blockedMs: Math.round(window.__m.over50), keyToFrame: { n: keys.length, median: Math.round(keys[keys.length >> 1]), p95: Math.round(keys[Math.floor(keys.length * 0.95)]), max: Math.round(keys.at(-1)) } });
			r.missingAfter = await missing();
			r.done = await s.o.store.getMeta(`recovered:${s.o.space}`);
			return r;
		}, n);
	},

	/** Verschlüsselter Space: 1000 Notizen hochladen, neues Gerät holt alles. */
	async e2ee(ctx) {
		const n = Number(process.env.E2EE ?? 1000);
		const tpl = await template(n);
		const pass = "bench passphrase mit worten";
		const a = await ctx.client("alice", { device: "A", vaultTemplate: await template(0) });
		await a.evaluate((p) => app.plugins.plugins.tandem.api.e2eeSetup(p, 100000), pass);
		// Beim Einrichten überlappen sich manchmal zwei Neustarts des Plugins, dann fragt es erneut nach der Passphrase.
		const open = () => a.evaluate(() => app.plugins.plugins.tandem.api.e2ee().unlocked && !!app.plugins.plugins.tandem.sync);
		await waitFor(open, { timeout: 5000 }).catch(() => a.evaluate((p) => app.plugins.plugins.tandem.api.e2eeUnlock(p), pass));
		await waitFor(open, { what: "entsperrt" });
		await idle(a);
		const t0 = now();
		await a.evaluate(
			async (n, lorem) => {
				await app.vault.createFolder("Massen");
				for (let i = 0; i < n; i++) await app.vault.create(`Massen/Notiz ${String(i).padStart(4, "0")}.md`, `# Notiz ${i}\n\n${lorem}\n`);
			},
			n,
			"Lorem ipsum dolor sit amet. ".repeat(20),
		);
		await idle(a, LONG);
		const r = { notes: n, uploadMs: Math.round(now() - t0) };
		const c = await ctx.client("carol", { device: "C", vaultTemplate: await template(0), login: false });
		await online(c, ctx.server.tokens.carol, "C");
		const t1 = now();
		await c.evaluate((p) => app.plugins.plugins.tandem.api.e2eeUnlock(p), pass);
		await waitFor(() => c.evaluate((n) => app.vault.getMarkdownFiles().filter((f) => f.path.startsWith("Massen/")).length >= n, n), { timeout: LONG, what: "Notizen bei C" });
		await idle(c, LONG);
		r.initialMs = Math.round(now() - t1);
		r.wrong = await wrongNotes(c, n);
		await rm(tpl, { recursive: true, force: true });
		return r;
	},
};

const wanted = (process.argv[3] ?? "alle") === "alle" ? Object.keys(S) : process.argv[3].split(",");
const out = { delayMsEachWay: DELAY, plugin: process.env.TANDEM_PLUGIN_DIR ?? "plugin" };
let failed = false;
for (const s of wanted) {
	const real = await startServer({ rust: true });
	const proxy = DELAY ? await latencyProxy(real.url, DELAY) : null;
	const server = { ...real, url: proxy?.url ?? real.url };
	const handles = [];
	const ctx = {
		server,
		async client(user, opts) {
			const h = await client(server, user, opts);
			h.evalTimeout = LONG;
			handles.push(h);
			return h;
		},
		async pair() {
			const a = await this.client("alice", { device: "A" });
			return [a, await this.client("bob", { device: "B" })];
		},
	};
	try {
		out[s] = await S[s](ctx);
	} catch (e) {
		failed = true;
		out[s] = { error: String(e.message).slice(0, 500) };
	} finally {
		for (const h of handles) await h.close().catch(() => {});
		await proxy?.close();
		await real.close();
	}
	console.log(s, JSON.stringify(out[s]));
}
if (process.env.OUT) await writeFile(process.env.OUT, JSON.stringify(out, null, 2));
process.exit(failed ? 1 : 0);
