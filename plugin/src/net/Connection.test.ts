import { expect, it, vi } from "vitest";
import { encodeFrame, Msg, SyncSub, type Frame } from "./protocol";

vi.stubGlobal("window", globalThis);
const { Connection } = await import("./Connection");

it("meldet Inhalt für ein Doc, das niemand mehr abonniert hat, aber keine bloße Nachfrage", () => {
	let ws!: { onmessage(e: { data: ArrayBuffer }): void };
	class Fake {
		readyState = 1;
		constructor() {
			ws = this as never;
		}
		send() {}
		close() {}
	}
	const c = new Connection({ url: "ws://x", token: "", device: "", WebSocketImpl: Fake as never });
	const got: string[] = [];
	c.onUnclaimed((d) => got.push(d));
	c.start();
	const recv = (f: Frame) => ws.onmessage({ data: new Uint8Array(encodeFrame(f)).buffer as ArrayBuffer });
	const h = { onSync: vi.fn(), onAwareness: () => {} };
	c.register("s/a", h);
	const data = new Uint8Array([0, 0]);
	recv({ type: Msg.Sync, doc: "s/a", sub: SyncSub.Update, data });
	expect(h.onSync).toHaveBeenCalledOnce();
	c.unregister("s/a", h);
	recv({ type: Msg.Sync, doc: "s/a", sub: SyncSub.Step1, data });
	expect(got).toEqual([]);
	recv({ type: Msg.Sync, doc: "s/a", sub: SyncSub.Update, data });
	recv({ type: Msg.EUpd, doc: "s/b", id: 1, data });
	expect(got).toEqual(["s/a", "s/b"]);
	c.stop();
});
