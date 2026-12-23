import { describe, expect, it } from "vitest";
import { AdaptiveLimiter } from "./limiter";

describe("AdaptiveLimiter", () => {
	it("beginnt auf schneller Leitung höher, auf schmaler oder ohne Anhaltspunkt vorsichtig", () => {
		const start = (bytes: number, ms: number) => {
			const l = new AdaptiveLimiter();
			l.measured(bytes, ms);
			return l.limit;
		};
		expect(start(250_000, 110)).toBe(64);
		// 1 Mbit/s
		expect(start(250_000, 2040)).toBe(16);
		// Kleiner Index
		expect(start(500, 80)).toBe(16);
	});

	it("wächst bis zur Obergrenze und halbiert, wenn Antworten sich stauen", async () => {
		const l = new AdaptiveLimiter();
		for (let i = 0; i < 1000; i++) void l.run(() => new Promise(() => {}));
		for (let i = 0; i < 500; i++) l.answered(80, true);
		expect(l.limit).toBe(128);
		l.answered(600, true);
		expect(l.limit).toBe(64);
		l.measured(250_000, 100);
		expect(l.limit).toBe(64);
	});
});
