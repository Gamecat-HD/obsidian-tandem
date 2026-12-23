// redeploy.sh gegen eine nachgebildete Docker-/Portainer-API (lokaler HTTP-Server). Aufruf: node --test deploy/redeploy.test.mjs
// Läuft auf einer Kopie des Skripts in einem Temp-Ordner: kein echter Bau, keine echte local.env, kein echter Token.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));

const oldConfig = () => ({
	Config: { Env: ["A=1", "TANDEM_PUBLIC_URL=http://alt", "TANDEM_TRUSTED_PROXIES=private"], User: "10001:10001", Labels: { l: "x" }, ExposedPorts: { "8080/tcp": {} } },
	HostConfig: { Binds: ["tandem-data:/data"], PortBindings: { "8080/tcp": [{ HostPort: "8095" }] }, Memory: 134217728, ReadonlyRootfs: true, NetworkMode: "web" },
	NetworkSettings: { Networks: { web: { Aliases: ["tandem"] } } },
});

/** Wie `inspect` die Angaben aus `create` zurückgibt. */
const inspectConfig = ({ HostConfig, NetworkingConfig, ...Config }) => ({ Config, HostConfig, NetworkSettings: { Networks: NetworkingConfig.EndpointsConfig } });

/** Kleine Docker-API mit Zustand. `hook(aktion, container, api)` darf vor der Ausführung eingreifen:
 *  Zahl = diesen HTTP-Code liefern, "drop" = Verbindung kappen, "lost" = ausführen, aber Antwort verlieren. */
async function fakeDocker({ hook = () => {}, extra = [], noTandem = false } = {}) {
	const list = [];
	let nextId = 0;
	const add = (name, running, cfg = oldConfig()) => {
		const c = { id: `${name}-${nextId++}`.padEnd(64, "0"), name, running, healthy: true, cfg };
		list.push(c);
		return c;
	};
	if (!noTandem) add("tandem", true);
	for (const n of extra) add(n, false);
	const api = { list, log: [], down: false, created: null, find: (r) => list.find((c) => c.id === r || c.name === r) };
	const server = createServer(async (req, res) => {
		const chunks = [];
		for await (const c of req) chunks.push(c);
		if (api.down) return req.socket.destroy();
		const url = new URL(req.url, "http://x");
		const path = url.pathname.replace("/api/endpoints/1/docker/", "");
		const send = (code, body = "") => res.writeHead(code).end(typeof body === "string" ? body : JSON.stringify(body));
		assert.equal(req.headers["x-api-key"], "test-token");
		const [, ref, sub] = path.split("/");
		const action = path === "build" ? "build" : ref === "create" ? "create" : req.method === "DELETE" ? "delete" : sub === "json" ? "inspect" : sub;
		const c = api.find(ref);
		if (action !== "inspect") api.log.push(`${action} ${c?.name ?? ref ?? ""}`.trim());
		const h = hook(action, c, api);
		if (h === "drop") return req.socket.destroy();
		if (typeof h === "number") return send(h, { message: "Testfehler" });
		const [code, body] = (() => {
			if (action === "build") return [200, '{"stream":"Successfully tagged tandem-server:latest\\n"}\n{"stream":"Successfully tagged tandem-server:9.9.9\\n"}\n'];
			if (action === "create") {
				const name = url.searchParams.get("name");
				if (api.find(name)) return [409, { message: "Name belegt" }];
				api.created = JSON.parse(Buffer.concat(chunks));
				return [201, { Id: add(name, false, inspectConfig(api.created)).id }];
			}
			if (!c) return [404, { message: "No such container" }];
			if (action === "inspect") return [200, { Id: c.id, Name: `/${c.name}`, State: { Status: c.running ? "running" : "exited", Health: { Status: !c.running ? "unhealthy" : c.healthy ? "healthy" : "starting" } }, ...c.cfg }];
			if (action === "stop") return c.running ? ((c.running = false), [204]) : [304];
			if (action === "start") {
				if (c.running) return [304];
				if (list.some((o) => o.running)) return [500, { message: "port is already allocated" }];
				c.running = true;
				return [204];
			}
			if (action === "rename") {
				const name = url.searchParams.get("name");
				if (api.find(name)) return [409, { message: "Name belegt" }];
				c.name = name;
				return [204];
			}
			if (action === "delete") {
				if (c.running && !url.searchParams.has("force")) return [409, { message: "läuft noch" }];
				list.splice(list.indexOf(c), 1);
				return [204];
			}
			return [400];
		})();
		if (h === "lost") return req.socket.destroy();
		send(code, body);
	});
	await new Promise((r) => server.listen(0, "127.0.0.1", r));
	api.url = `http://127.0.0.1:${server.address().port}`;
	api.close = () => (server.closeAllConnections(), server.close());
	return api;
}

function repo(api, env = "") {
	const dir = mkdtempSync(join(tmpdir(), "tandem-redeploy-test-"));
	for (const d of ["deploy", "server", "bin", "run", "tmp"]) mkdirSync(join(dir, d));
	for (const f of ["redeploy.sh", "Dockerfile.prebuilt"]) copyFileSync(join(HERE, f), join(dir, "deploy", f));
	const script = (f, body) => (writeFileSync(join(dir, f), `#!/usr/bin/env bash\n${body}\n`), chmodSync(join(dir, f), 0o755));
	script("server/build-static.sh", 'd="$(dirname "$0")/target/x86_64-unknown-linux-musl/release"; mkdir -p "$d"; echo binary > "$d/tandem-server"');
	script("bin/sleep", "exec /usr/bin/env -i /bin/sleep 0.02"); // Wartezeiten des Skripts verkürzen
	writeFileSync(join(dir, "server/Cargo.toml"), '[package]\nname = "tandem-server"\nversion = "9.9.9"\n');
	writeFileSync(join(dir, "token"), "test-token\n");
	writeFileSync(join(dir, "deploy/local.env"), `PORTAINER_URL=${api.url}\nPORTAINER_ENDPOINT=1\nPORTAINER_TOKEN_FILE=${dir}/token\nTANDEM_PUBLIC_URL=http://neu\n${env}\n`);
	return dir;
}

/** Skript laufen lassen; `api.kill(signal)` bricht es (samt Kindprozessen, wie Strg+C im Terminal) ab. */
async function run(opts = {}) {
	const api = await fakeDocker(opts);
	const dir = repo(api, opts.env);
	const p = spawn("bash", [join(dir, "deploy/redeploy.sh")], {
		detached: true,
		env: { PATH: `${dir}/bin:${process.env.PATH}`, HOME: dir, XDG_RUNTIME_DIR: `${dir}/run`, TMPDIR: `${dir}/tmp`, LANG: "C.UTF-8" },
	});
	api.kill = (sig) => process.kill(-p.pid, sig);
	let out = "";
	p.stdout.on("data", (d) => (out += d));
	p.stderr.on("data", (d) => (out += d));
	const timer = setTimeout(() => process.kill(-p.pid, "SIGKILL"), 60_000);
	const code = await new Promise((r) => p.on("close", (c, s) => r(c ?? s)));
	clearTimeout(timer);
	api.close();
	const leftover = readdirSync(join(dir, "tmp"));
	rmSync(dir, { recursive: true, force: true });
	assert.deepEqual(leftover, [], "Temp-Ordner aufgeräumt");
	return { code, out, api, names: api.list.map((c) => `${c.name}${c.running ? " läuft" : ""}`) };
}

const isOld = (api) => api.find("tandem")?.id.startsWith("tandem-0");
/** Der alte Container läuft wieder unter seinem Namen, sonst ist nichts übrig. */
function assertOldBack(r) {
	assert.notEqual(r.code, 0, r.out);
	assert.deepEqual(r.names, ["tandem läuft"], r.out);
	assert.ok(isOld(r.api), "es ist der alte Container");
}
const isNew = (c) => c?.id.startsWith("tandem-neu");

test("Erfolg: neuer Container läuft mit übernommenen Einstellungen, der alte ist weg", async () => {
	const r = await run();
	assert.equal(r.code, 0, r.out);
	assert.deepEqual(r.names, ["tandem läuft"]);
	assert.ok(!isOld(r.api));
	assert.match(r.out, /9\.9\.9 läuft \(healthy\)/);
	const c = r.api.created;
	assert.deepEqual(c.HostConfig, oldConfig().HostConfig);
	assert.deepEqual(c.Env, ["A=1", "TANDEM_TRUSTED_PROXIES=private", "TANDEM_PUBLIC_URL=http://neu"]);
	assert.deepEqual([c.User, c.Labels, c.ExposedPorts], ["10001:10001", { l: "x" }, { "8080/tcp": {} }]);
	assert.deepEqual(c.NetworkingConfig.EndpointsConfig, { web: { Aliases: ["tandem"] } });
	assert.deepEqual(r.api.log, ["build", "create create", "stop tandem", "rename tandem", "rename tandem-neu", "start tandem", "delete tandem-alt"]);
});

test("TANDEM_TRUSTED_PROXIES aus local.env hat Vorrang", async () => {
	const r = await run({ env: "TANDEM_TRUSTED_PROXIES=private,cloudflare" });
	assert.equal(r.code, 0, r.out);
	assert.ok(r.api.created.Env.includes("TANDEM_TRUSTED_PROXIES=private,cloudflare"));
	assert.ok(!r.api.created.Env.includes("TANDEM_TRUSTED_PROXIES=private"));
});

test("alter Container war schon gestoppt (stop → 304): kein Fehler", async () => {
	const r = await run({ hook: (a, c) => void (a === "stop" && (c.running = false)) });
	assert.equal(r.code, 0, r.out);
	assert.deepEqual(r.names, ["tandem läuft"]);
});

test("create scheitert: der alte Container wird gar nicht angehalten", async () => {
	const r = await run({ hook: (a) => (a === "create" ? 500 : undefined) });
	assertOldBack(r);
	assert.ok(!r.api.log.some((l) => l.startsWith("stop")));
	assert.match(r.out, /nicht angehalten/);
});

test("create ausgeführt, Antwort verloren: tandem-neu wird aufgeräumt", async () => {
	const r = await run({ hook: (a) => (a === "create" ? "lost" : undefined) });
	assertOldBack(r);
	assert.ok(!r.api.log.some((l) => l.startsWith("stop")));
});

for (const step of ["stop", "rename", "start"])
	for (const how of [500, "drop", "lost"])
		test(`${step} scheitert (${how}): alter Container läuft wieder`, async () => {
			let done = false;
			const r = await run({ hook: (a, c) => (a === step && !done && (step !== "start" || isNew(c)) ? ((done = true), how) : undefined) });
			assertOldBack(r);
			assert.match(r.out, /läuft wieder der bisherige Container/);
		});

test("Umbenennen des neuen Containers scheitert: alter Container läuft wieder", async () => {
	const r = await run({ hook: (a, c) => (a === "rename" && isNew(c) ? 500 : undefined) });
	assertOldBack(r);
});

test("neuer Container wird nie healthy: alter Container läuft wieder", async () => {
	const r = await run({ hook: (a, c) => void (a === "start" && isNew(c) && (c.healthy = false)) });
	assertOldBack(r);
	assert.match(r.out, /nicht healthy \(starting\)/);
	assert.match(r.out, /läuft wieder der bisherige Container/);
});

test("API fällt nach dem Umbenennen aus und kommt wieder: alter Container läuft wieder", async () => {
	let fails = 0;
	const r = await run({ hook: (a, c, api) => (a === "start" && isNew(c) ? "drop" : api.log.includes("start tandem") && fails < 8 ? (fails++, "drop") : undefined) });
	assert.equal(fails, 8);
	assertOldBack(r);
});

test("API-Aussetzer beim Warten auf healthy: kein Rückweg nötig", async () => {
	let n = 0;
	const r = await run({ hook: (a, c) => (a === "inspect" && isNew(c) && n++ < 5 ? (n % 2 ? "drop" : 502) : undefined) });
	assert.equal(r.code, 0, r.out);
	assert.ok(!isOld(r.api));
});

test("API bleibt weg: klare Meldung mit Handgriffen, der alte Container bleibt erhalten", async () => {
	const r = await run({ hook: (a, c, api) => void (a === "start" && (api.down = true)) || (a === "start" ? "drop" : undefined) });
	assert.notEqual(r.code, 0);
	assert.match(r.out, /Rückweg nicht abgeschlossen/);
	assert.match(r.out, /Von Hand/);
	assert.ok(r.api.find("tandem-alt"));
});

test("alter Container kommt zurück, wird aber nicht healthy: wird gemeldet", async () => {
	const r = await run({ hook: (a, c) => (a === "start" ? ((c.healthy = false), undefined) : undefined) });
	assert.notEqual(r.code, 0);
	assert.ok(isOld(r.api));
	assert.match(r.out, /gestartet, aber nicht healthy/);
});

for (const sig of ["SIGINT", "SIGTERM", "SIGHUP"])
	test(`Abbruch per ${sig} beim Warten, zweites Signal im Rückweg: alter Container läuft wieder`, async () => {
		let n = 0;
		const r = await run({
			hook: (a, c, api) => {
				if (a === "start" && isNew(c)) c.healthy = false;
				if (a === "inspect" && isNew(c) && c.running && ++n === 3) api.kill(sig);
				if (a === "delete") api.kill(sig);
			},
		});
		assertOldBack(r);
		assert.ok(n <= 4, "Abbruch wirkt sofort");
	});

test("SIGINT direkt nach dem Stoppen: alter Container läuft wieder", async () => {
	const r = await run({ hook: (a, c, api) => (a === "stop" ? (api.kill("SIGINT"), "lost") : undefined) });
	assertOldBack(r);
});

test("SIGINT beim Bauen: nichts angefasst", async () => {
	const r = await run({ hook: (a, c, api) => void (a === "build" && api.kill("SIGINT")) });
	assertOldBack(r);
	assert.deepEqual(r.api.log, ["build"]);
});

for (const [name, opts, msg] of [
	["tandem-alt vorhanden", { extra: ["tandem-alt"] }, /schon einen Container „tandem-alt“/],
	["tandem-neu vorhanden", { extra: ["tandem-neu"] }, /schon einen Container „tandem-neu“/],
	["tandem fehlt", { noTandem: true }, /„tandem“ nicht gefunden/],
	["API nicht erreichbar", { hook: () => "drop" }, /nicht erreichbar/],
	["Token abgelehnt", { hook: () => 401 }, /nicht erreichbar \(HTTP 401\)/],
])
	test(`${name}: Abbruch, bevor etwas passiert`, async () => {
		const r = await run(opts);
		assert.equal(r.code, 1, r.out);
		assert.match(r.out, msg);
		assert.deepEqual(r.api.log, [], "nichts gebaut, gestoppt oder gelöscht");
	});

test("tandem-alt lässt sich am Ende nicht löschen: neuer läuft, Warnung", async () => {
	const r = await run({ hook: (a) => (a === "delete" ? 500 : undefined) });
	assert.equal(r.code, 0, r.out);
	assert.ok(r.names.includes("tandem läuft") && !isOld(r.api));
	assert.match(r.out, /WARNUNG: „tandem-alt“/);
});

test("zwei Deploys gleichzeitig: der zweite wartet auf den ersten", async (t) => {
	const api = await fakeDocker();
	t.after(() => api.close());
	const dir = repo(api);
	t.after(() => rmSync(dir, { recursive: true, force: true }));
	const env = { PATH: `${dir}/bin:${process.env.PATH}`, HOME: dir, XDG_RUNTIME_DIR: `${dir}/run`, TMPDIR: `${dir}/tmp` };
	const one = () => new Promise((r) => spawn("bash", [join(dir, "deploy/redeploy.sh")], { env, stdio: "ignore" }).on("close", r));
	assert.deepEqual(await Promise.all([one(), one()]), [0, 0]);
	const second = api.log.indexOf("build", 1);
	assert.equal(api.log.indexOf("delete tandem-alt"), second - 1);
	assert.equal(api.list.length, 1);
});
