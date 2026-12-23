import { describe, expect, it, vi } from "vitest";
import { DiskBridge } from "./DiskBridge";

vi.mock("obsidian", () => ({
	normalizePath: (p: string) => p,
	TFile: class {},
	TFolder: class {},
}));

function setup(trashFile: (f: unknown) => Promise<unknown>) {
	const file = { path: "Ordner/Notiz.md" };
	let exists = true;
	const vault = {
		getAbstractFileByPath: vi.fn((p: string) => (p === file.path && exists ? file : null)),
		getFolderByPath: vi.fn(() => null),
		delete: vi.fn(async () => {
			exists = false;
		}),
	};
	const app = { vault, fileManager: { trashFile: vi.fn(trashFile) } };
	const bridge = new DiskBridge(app as never, {} as never, {} as never, {} as never);
	return {
		bridge,
		app,
		file,
		vault,
		removeFromVault: () => {
			exists = false;
		},
	};
}

describe("DiskBridge.trash", () => {
	it("löscht endgültig, wenn der System-Papierkorb false liefert", async () => {
		const { bridge, app, file, vault } = setup(async () => false);
		await bridge.trash("Ordner/Notiz.md");
		expect(app.fileManager.trashFile).toHaveBeenCalledWith(file);
		expect(vault.delete).toHaveBeenCalledWith(file);
		expect(bridge.isOwnDelete("Ordner/Notiz.md")).toBe(true);
	});

	it("löscht endgültig, wenn der Papierkorb einen Fehler wirft", async () => {
		const { bridge, vault } = setup(async () => {
			throw new Error("kein Papierkorb");
		});
		await bridge.trash("Ordner/Notiz.md");
		expect(vault.delete).toHaveBeenCalledOnce();
	});

	it("löscht nicht doppelt, wenn die Datei trotz false schon weg ist", async () => {
		const { bridge, vault, removeFromVault } = setup(async () => {
			removeFromVault();
			return false;
		});
		await bridge.trash("Ordner/Notiz.md");
		expect(vault.delete).not.toHaveBeenCalled();
	});

	it("löscht nicht zusätzlich, wenn trashFile erfolgreich war", async () => {
		const { bridge, app, vault, removeFromVault } = setup(async () => {
			removeFromVault();
			return true;
		});
		await bridge.trash("Ordner/Notiz.md");
		expect(app.fileManager.trashFile).toHaveBeenCalledOnce();
		expect(vault.delete).not.toHaveBeenCalled();
	});
});
