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
		day: empty, week: empty, month: empty, all: empty,
		hourly: Array.from({ length: 24 }, (_, index) => bar(index, 0)),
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
	it('is by the hour for a day, and by the day for the rest', () => {
		const stats = report();
		expect(barsFor(stats, 'day')).toEqual({ bars: stats.hourly, grain: 'hour' });
		expect(barsFor(stats, 'week').bars).toHaveLength(7);
		expect(barsFor(stats, 'week').bars.at(-1)).toBe(stats.daily.at(-1));
		expect(barsFor(stats, 'month').bars).toHaveLength(30);
		expect(barsFor(stats, 'all').grain).toBe('day');
	});

	it('draws bars against the largest, or against the limit when it is higher', () => {
		const bars = [bar(0, 10), bar(1, 40), bar(2, 0)];
		expect(heights(bars)).toEqual([25, 100, 0]);
		expect(heights(bars, 80)).toEqual([12.5, 50, 0]);
		expect(heights([bar(0, 0)])).toEqual([0]);
	});
});

describe('what held the queue back', () => {
	const summary = (holds: StatsSummary['holds']): StatsSummary => ({ ...report().day, holds });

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
