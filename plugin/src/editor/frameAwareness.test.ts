import { expect, it } from "vitest";
import * as Y from "yjs";
import { Awareness, applyAwarenessUpdate, encodeAwarenessUpdate } from "y-protocols/awareness";
import { frameAwareness } from "./frameAwareness";

it("fasst fremde Änderungen je Bild zusammen, Zustände sind sofort aktuell, off() verwirft Wartendes", () => {
	let frames: (() => void)[] = [];
	const win = { requestAnimationFrame: (f: FrameRequestCallback) => frames.push(() => f(0)), cancelAnimationFrame: (id: number) => void (frames[id - 1] = () => {}) };
	const run = () => {
		const f = frames;
		frames = [];
		for (const x of f) x();
	};
	const aw = new Awareness(new Y.Doc());
	const view = frameAwareness(aw, () => win);
	const seen: number[][] = [];
	const fn = (c: { added: number[]; updated: number[] }) => seen.push([...c.added, ...c.updated].sort());
	view.on("change", fn);
	const peers = [1, 2, 3].map((id) => {
		const d = new Y.Doc();
		d.clientID = id;
		return new Awareness(d);
	});
	for (const p of peers) {
		p.setLocalState({ cursor: 1 });
		applyAwarenessUpdate(aw, encodeAwarenessUpdate(p, [p.clientID]), "x");
	}
	expect(seen).toEqual([]);
	expect(view.getStates().get(2)).toEqual({ cursor: 1 });
	run();
	expect(seen).toEqual([[1, 2, 3]]);
	// Eigener Zustand über die Hülle landet in der echten Awareness
	view.setLocalStateField("cursor", 7);
	expect(aw.getLocalState()).toEqual({ cursor: 7 });
	view.off("change", fn);
	run();
	expect(seen.length).toBe(1);
	for (const p of [...peers, aw]) p.destroy();
});
