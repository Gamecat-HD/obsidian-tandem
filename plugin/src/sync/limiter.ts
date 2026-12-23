/** Begrenzte Parallelität für Hintergrund-Abgleiche. */
export class Limiter {
	private active = 0;
	private waiting: (() => void)[] = [];
	constructor(protected max: number) {}

	async run<T>(fn: () => Promise<T>): Promise<T> {
		if (this.active >= this.max) await new Promise<void>((ok) => this.waiting.push(ok));
		else this.active++;
		try {
			return await fn();
		} finally {
			this.active--;
			this.wake();
		}
	}

	/** Wartende starten, solange Platz ist (sie übernehmen ihn sofort, niemand drängelt sich dazwischen). */
	protected wake() {
		while (this.active < this.max && this.waiting.length) {
			this.active++;
			this.waiting.shift()!();
		}
	}

	protected get busy() {
		return this.waiting.length > 0;
	}
}

const START = 16;
const MIN = 4;
const MAX = 128;
/** Startwert nach gemessener Leitung: so viele Notizen dieser Größe, wie sie in dieser Zeit überträgt, höchstens `START_MAX`. */
const START_MAX = 64;
const NOTE_BYTES = 8192;
const START_MS = 250;

/**
 * Passt die Parallelität an die Antwortzeit des Servers an: Auf einer langen, aber breiten Leitung (Rundlaufzeit) bringen
 * viele Abos auf einmal viel; auf einer schmalen teilen sie sich nur die Bandbreite, und jede Antwort kommt später.
 * Obergrenze: Ein Abo erzeugt bis zu 3 Frames, der Sendekanal des Servers fasst 2048 – ist er voll, trennt er.
 */
export class AdaptiveLimiter extends Limiter {
	private best = Infinity;
	/** So viele Antworten nach einer Änderung noch abwarten: Sie wurden mit der alten Parallelität gefragt. */
	private settling = 0;

	constructor() {
		super(START);
	}

	get limit() {
		return this.max;
	}

	/** Neue Verbindung, womöglich anderes Netz. */
	reset() {
		this.max = START;
		this.best = Infinity;
		this.settling = 0;
	}

	/**
	 * Die Leitung hat eben `bytes` in `ms` geliefert (Index beim Verbinden): War das viel und schnell, gleich mit mehr
	 * beginnen statt sich über mehrere Rundläufe heranzutasten. Kleine Antworten sagen nichts aus und ändern nichts.
	 */
	measured(bytes: number, ms: number) {
		if (this.max !== START) return;
		this.max = Math.max(START, Math.min(START_MAX, Math.floor(((bytes / Math.max(ms, 1)) * START_MS) / NOTE_BYTES)));
		this.wake();
	}

	/** Antwort auf ein Abo nach `ms`; `ok` false: keine. */
	answered(ms: number, ok: boolean) {
		if (this.settling > 0) this.settling--;
		if (!ok) {
			this.max = MIN;
			this.settling = MIN;
			return;
		}
		this.best = Math.min(this.best, ms);
		if (ms > this.best * 3 + 250) {
			if (this.settling > 0) return;
			this.max = Math.max(MIN, Math.floor(this.max / 2));
			this.settling = this.max * 2;
		} else if (this.settling === 0 && this.busy && this.max < MAX) {
			this.max++;
			this.wake();
		}
	}
}
