import { api } from '#lib/api.ts';
import type { VpnOverview, VpnStatus } from '#lib/types.ts';

/** How often the state is asked for, so that the band follows a tunnel that drops or comes back. */
const REFRESH_MS = 10_000;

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

	private timer: ReturnType<typeof setInterval> | undefined;

	get status(): VpnStatus {
		return this.overview.status;
	}

	/** Reads the state, and keeps reading it while the application is open. */
	start() {
		void this.refresh();
		clearInterval(this.timer);
		this.timer = setInterval(() => {
			if (!this.busy && !document.hidden) void this.refresh();
		}, REFRESH_MS);
	}

	stop() {
		clearInterval(this.timer);
		this.overview = { status: off, servers: [], selected: null };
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
		}
	}

	/** Takes the state an answer brings, without waiting. */
	adopt(overview: VpnOverview) {
		this.overview = overview;
	}
}

export const vpn = new VpnState();
