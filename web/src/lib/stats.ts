import type { StatsBar, StatsReport, StatsSummary } from './types';

export type Period = 'day' | 'week' | 'month' | 'all';

/** What a bar of the chart stands for. */
export type Grain = 'hour' | 'day';

/** The bars of the chart for a period: hours for the last day, days for the rest (30 at most). */
export function barsFor(report: StatsReport, period: Period): { bars: StatsBar[]; grain: Grain } {
	if (period === 'day') return { bars: report.hourly, grain: 'hour' };
	return { bars: period === 'week' ? report.daily.slice(-7) : report.daily, grain: 'day' };
}

/** The reasons the queue holds back, from the ones that come from the account's limits to the ordinary pauses. */
export const HOLD_REASONS = [
	'daily_limit',
	'hourly_limit',
	'ultra_patient',
	'rate_limited',
	'break_volume',
	'break_tracks',
	'break_albums',
	'quiet_hours',
	'between_albums',
	'unreachable'
] as const;

export type HoldReason = (typeof HOLD_REASONS)[number];

/** What held the queue back in a period: the reasons that did, the longest first. A reason a newer server knows is kept. */
export function holdsOf(summary: StatsSummary): { reason: string; count: number; seconds: number }[] {
	const rank = (reason: string) => {
		const index = HOLD_REASONS.indexOf(reason as HoldReason);
		return index === -1 ? HOLD_REASONS.length : index;
	};
	return Object.entries(summary.holds)
		.filter(([, hold]) => hold.count > 0 || hold.seconds > 0)
		.map(([reason, hold]) => ({ reason, ...hold }))
		.sort((a, b) => b.seconds - a.seconds || rank(a.reason) - rank(b.reason));
}

/** A share of a whole, from 0 to 100. */
export function share(part: number, whole: number): number {
	if (whole <= 0) return 0;
	return Math.max(0, Math.min(100, (part / whole) * 100));
}

/** How tall each bar is, from 0 to 100, against the largest of them or the limit that is drawn. */
export function heights(bars: StatsBar[], ceiling = 0): number[] {
	const top = Math.max(ceiling, ...bars.map((bar) => bar.bytes));
	return bars.map((bar) => (top > 0 ? (bar.bytes / top) * 100 : 0));
}
