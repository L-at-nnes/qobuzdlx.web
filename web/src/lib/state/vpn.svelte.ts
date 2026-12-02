import { api } from '#lib/api.ts';
import type { VpnOverview, VpnStatus } from '#lib/types.ts';

/** How often the state is asked for, so that the band follows a tunnel that drops or comes back. */
const REFRESH_MS = 10_000;
/** While a connection is being made, the outcome is waited for closely. */
const CONNECTING_MS = 1_000;

const off: VpnStatus = {
	enabled: false,
	phase: 'off',
	failure: null,
	server: null,
	exit: null,
	handshake_age_seconds: null,
	connected_seconds: null,
	qobuz: null
};

class VpnState {
	overview = $state<VpnOverview>({ status: off, servers: [], selected: null });
	/** Something is being done that waits for the server (connecting, changing, testing). */
	busy = $state<'switch' | 'change' | 'test' | null>(null);

	private timer: ReturnType<typeof setTimeout> | undefined;
	private running = false;

	get status(): VpnStatus {
		return this.overview.status;
	}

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
		this.overview = { status: off, servers: [], selected: null };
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
			this.overview = await api.vpn();
		} catch {
			// The next round asks again; what is shown stays
		}
	}

	/** Runs an action that answers with the new state, and shows that it is waiting. */
	async run(kind: 'switch' | 'change' | 'test', action: () => Promise<VpnOverview>) {
		this.busy = kind;
		try {
			this.overview = await action();
		} finally {
			this.busy = null;
			// An answer that says it is connecting makes the next reading come sooner
			if (this.running) this.schedule();
		}
	}

	/** Takes the state an answer brings, without waiting. */
	adopt(overview: VpnOverview) {
		this.overview = overview;
	}
}

export const vpn = new VpnState();
