import { describe, expect, it, vi } from "vitest";

vi.mock("obsidian", () => ({ normalizePath: (p: string) => p, TFile: class {}, TFolder: class {}, MarkdownView: class {}, Notice: class {}, Platform: {}, requestUrl: () => {}, setIcon: () => {}, setTooltip: () => {} }));
(globalThis as { window?: unknown }).window ??= globalThis;
const { SpaceSync } = await import("./SpaceSync");

/** SpaceSync mit einem Abgleich, dessen Ergebnis der Test bestimmt; nur der gespeicherte Stand wird geprüft. */
function sync(reconcile: (id: string) => Promise<boolean | null>) {
	const meta: [string, unknown][] = [];
	const setMeta = async (k: string, v: unknown) => void meta.push([k, v]);
	const store = { getMeta: async () => undefined, setMeta, setMetaDurable: setMeta };
	const conn = { status: "online", onStatus: () => () => {}, send: () => true };
	const s = new SpaceSync({ app: {}, conn, store, space: "s", ignore: [] } as never);
	const x = s as unknown as Record<string, unknown> & { trackReconcile(id: string): void; settle(): Promise<void>; seqDone: number };
	x.started = true;
	x.index = { get: () => ({ path: "N.md", kind: "md" }) };
	x.bridge = { reconcile };
	return { x, meta, seqs: () => meta.filter(([k]) => k === "seq:s").map(([, v]) => v) };
}
const tick = () => new Promise((ok) => setTimeout(ok, 5));

describe("Sequenznummer", () => {
	it("wird erst gespeichert, wenn alles Gemeldete verarbeitet ist", async () => {
		let finish!: (ok: boolean) => void;
		const { x, seqs } = sync(() => new Promise((ok) => (finish = ok)));
		x.seq = 7;
		x.trackReconcile("a");
		await x.settle();
		expect(seqs()).toEqual([]);
		expect(x.seqDone).toBe(0);
		await tick();
		finish(true);
		await tick();
		await x.settle();
		expect(seqs()).toEqual([7]);
		expect(x.seqDone).toBe(7);
	});

	it("rückt vor, wenn ein Abgleich den Server nicht erreicht hat, aber erst nach dem Vermerk der offenen Notiz", async () => {
		let ok = false;
		const { x, meta } = sync(async () => ok);
		x.seq = 7;
		x.trackReconcile("a");
		await tick();
		await x.settle();
		expect(meta.slice(0, 2)).toEqual([["incomplete:s", ["a"]], ["seq:s", 7]]);
		ok = true;
		x.trackReconcile("a");
		await tick();
		await x.settle();
		expect(meta.filter(([k]) => k === "incomplete:s").at(-1)).toEqual(["incomplete:s", []]);
	});
});
