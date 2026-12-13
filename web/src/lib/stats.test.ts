import { describe, expect, it } from 'vitest';
import { barsFor, heights, holdsOf, share } from './stats';
import type { StatsBar, StatsReport, StatsSummary } from './types';

const bar = (at: number, bytes: number): StatsBar => ({ at, bytes, tracks: 0, albums: 0 });

function report(): StatsReport {
	const empty: StatsSummary = {
		bytes: 0, tracks: 0, albums: 0, skipped: 0, failed: 0,
		active_seconds: 0, average_bps: 0, peak_bps: 0, holds: {}
	};
	return {
		since: null,
		today: empty, yesterday: empty, two_days_ago: empty, three_days_ago: empty,
		last_7_days: empty, last_15_days: empty, last_30_days: empty, all: empty,
		hours: Array.from({ length: 4 }, (_, day) =>
			Array.from({ length: 24 }, (_, index) => bar(day * 100 + index, 0))
		),
		daily: Array.from({ length: 30 }, (_, index) => bar(index, 0)),
		qualities: {},
		live: { running: false, bytes_per_second: 0, wait: null },
		limits: {
			daily_limit_bytes: 0, used_bytes: 0, next_reset_at: null,
			tracks_per_hour: 0, tracks_last_hour: 0, tracks_last_day: 0, ultra_patient: false
		}
	};
}

describe('the chart of a period', () => {
	it('is by the hour for one day, from midnight, whichever of the last four it is', () => {
		const stats = report();
		expect(barsFor(stats, 'today')).toEqual({ bars: stats.hours[0], grain: 'hour' });
		expect(barsFor(stats, 'yesterday').bars).toBe(stats.hours[1]);
		expect(barsFor(stats, 'two_days_ago').bars).toBe(stats.hours[2]);
		expect(barsFor(stats, 'three_days_ago').bars).toBe(stats.hours[3]);
	});

	it('is by the day for a stretch of days, today last', () => {
		const stats = report();
		for (const [period, days] of [['last_7_days', 7], ['last_15_days', 15], ['last_30_days', 30]] as const) {
			const { bars, grain } = barsFor(stats, period);
			expect(bars).toHaveLength(days);
			expect(bars.at(-1)).toBe(stats.daily.at(-1));
			expect(grain).toBe('day');
		}
		expect(barsFor(stats, 'all').bars).toHaveLength(30);
	});

	it('draws bars against the largest, or against the limit when it is higher', () => {
		const bars = [bar(0, 10), bar(1, 40), bar(2, 0)];
		expect(heights(bars)).toEqual([25, 100, 0]);
		expect(heights(bars, 80)).toEqual([12.5, 50, 0]);
		expect(heights([bar(0, 0)])).toEqual([0]);
	});

	it('can count albums or tracks instead of bytes', () => {
		const bars: StatsBar[] = [
			{ at: 0, bytes: 900, tracks: 5, albums: 1 },
			{ at: 1, bytes: 100, tracks: 20, albums: 4 },
			{ at: 2, bytes: 0, tracks: 0, albums: 0 }
		];
		expect(heights(bars, 0, 'albums')).toEqual([25, 100, 0]);
		expect(heights(bars, 0, 'tracks')).toEqual([25, 100, 0]);
		expect(heights(bars, 0, 'bytes')[0]).toBe(100);
	});
});

describe('what held the queue back', () => {
	const summary = (holds: StatsSummary['holds']): StatsSummary => ({ ...report().today, holds });

	it('lists what held it, the longest first, and leaves out what did not', () => {
		const list = holdsOf(
			summary({
				between_albums: { count: 40, seconds: 600 },
				daily_limit: { count: 1, seconds: 7200 },
				hourly_limit: { count: 0, seconds: 0 },
				rate_limited: { count: 2, seconds: 600 }
			})
		);
		expect(list.map((hold) => hold.reason)).toEqual(['daily_limit', 'rate_limited', 'between_albums']);
	});

	it('breaks a tie by the order of the limits, and keeps a reason it does not know', () => {
		const list = holdsOf(
			summary({
				between_albums: { count: 1, seconds: 60 },
				a_future_reason: { count: 1, seconds: 60 },
				hourly_limit: { count: 1, seconds: 60 }
			})
		);
		expect(list.map((hold) => hold.reason)).toEqual(['hourly_limit', 'between_albums', 'a_future_reason']);
	});
});

describe('shares', () => {
	it('are a percentage kept between 0 and 100', () => {
		expect(share(25, 100)).toBe(25);
		expect(share(150, 100)).toBe(100);
		expect(share(5, 0)).toBe(0);
		expect(share(-5, 100)).toBe(0);
	});
});
