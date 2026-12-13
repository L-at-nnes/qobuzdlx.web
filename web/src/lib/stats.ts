import type { StatsBar, StatsReport, StatsSummary } from './types';

/** One calendar day, or the last few of them (today included), or everything. */
export const PERIODS = [
	'today',
	'yesterday',
	'two_days_ago',
	'three_days_ago',
	'last_7_days',
	'last_15_days',
	'last_30_days',
	'all'
] as const;

export type Period = (typeof PERIODS)[number];

/** What a bar of the chart stands for. */
export type Grain = 'hour' | 'day';

/** How many days back each single day is, and how many days each stretch of days has. */
const DAY_BACK: Partial<Record<Period, number>> = {
	today: 0,
	yesterday: 1,
	two_days_ago: 2,
	three_days_ago: 3
};
const DAYS_OF: Partial<Record<Period, number>> = {
	last_7_days: 7,
	last_15_days: 15,
	last_30_days: 30
};

/** The bars of the chart for a period: the hours of a day, or the days of a stretch of days (30 at most). */
export function barsFor(report: StatsReport, period: Period): { bars: StatsBar[]; grain: Grain } {
	const back = DAY_BACK[period];
	if (back !== undefined) return { bars: report.hours[back], grain: 'hour' };
	return { bars: report.daily.slice(-(DAYS_OF[period] ?? report.daily.length)), grain: 'day' };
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

/** What the chart counts: the volume, the albums or the tracks. */
export const METRICS = ['bytes', 'albums', 'tracks'] as const;

export type Metric = (typeof METRICS)[number];

/** How tall each bar is, from 0 to 100, against the largest of them or the limit that is drawn. */
export function heights(bars: StatsBar[], ceiling = 0, metric: Metric = 'bytes'): number[] {
	const top = Math.max(ceiling, ...bars.map((bar) => bar[metric]));
	return bars.map((bar) => (top > 0 ? (bar[metric] / top) * 100 : 0));
}
