import { api } from '#lib/api.ts';
import type { VpnStatus } from '#lib/types.ts';

/** How often gluetun is asked, so that the band follows a tunnel that drops or comes back. */
const REFRESH_MS = 10_000;
/** While a connection is being made, the outcome is waited for closely. */
const CONNECTING_MS = 1_000;

const off: VpnStatus = {
	available: false,
	enabled: false,
	phase: 'off',
	failure: null,
	server: null,
	exit: null,
	qobuz: null,
	auto: { enabled: true, searching: false, attempts: 0, max: 100, gave_up: false }
};

class VpnState {
	status = $state<VpnStatus>(off);
	/** A request is in flight: switching, changing server, testing Qobuz. */
	busy = $state<'switch' | 'change' | 'test' | null>(null);

	private timer: ReturnType<typeof setTimeout> | undefined;
	private running = false;

	/** A request is in flight, or a connection is being made: nothing else should be started. */
	get working(): boolean {
		return this.busy !== null || this.status.phase === 'connecting';
	}

	/** Reads the state, and keeps reading it while the application is open. */
	start() {
		this.running = true;
		void this.refresh().finally(() => this.schedule());
	}

	stop() {
		this.running = false;
		clearTimeout(this.timer);
		this.status = off;
	}

	private schedule() {
		clearTimeout(this.timer);
		if (!this.running) return;
		const wait = this.status.phase === 'connecting' ? CONNECTING_MS : REFRESH_MS;
		this.timer = setTimeout(() => {
			const read = !this.busy && !document.hidden ? this.refresh() : Promise.resolve();
			void read.finally(() => this.schedule());
		}, wait);
	}

	async refresh() {
		try {
			this.status = await api.vpn();
		} catch {
			// The next round asks again; what is shown stays
		}
	}

	/** Runs an action that answers with the new state, and shows that it is waiting. */
	async run(kind: 'switch' | 'change' | 'test', action: () => Promise<VpnStatus>) {
		this.busy = kind;
		try {
			this.status = await action();
		} finally {
			this.busy = null;
			// An answer that says it is connecting makes the next reading come sooner
			if (this.running) this.schedule();
		}
	}
}

export const vpn = new VpnState();
