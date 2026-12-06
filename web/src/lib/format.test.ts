import { describe, expect, it } from 'vitest';
import { formatAge, formatBytes, formatDuration, formatSpeed } from './format';

describe('speeds', () => {
	it('are written in megabytes from one megabyte a second', () => {
		expect(formatSpeed(1.2 * 1000 * 1000)).toBe('1.2 MB/s');
		expect(formatSpeed(25 * 1000 * 1000)).toBe('25.0 MB/s');
	});

	it('are written in kilobytes below that', () => {
		expect(formatSpeed(640 * 1000)).toBe('640 KB/s');
		expect(formatSpeed(10)).toBe('1 KB/s');
	});

	it('use the decimal mark of the language', () => {
		expect(formatSpeed(1.5 * 1000 * 1000, 'fr')).toBe('1,5 MB/s');
	});

	it('are empty when nothing is moving', () => {
		expect(formatSpeed(0)).toBe('');
		expect(formatSpeed(-3)).toBe('');
	});
});

describe('ages', () => {
	it('tell old from new', () => {
		expect(formatAge(10)).toBe('< 1 min');
		expect(formatAge(180)).toBe('3 min');
		expect(formatAge(7300)).toBe('2 h');
		expect(formatAge(200000)).toBe('2 d');
	});
});

describe('volumes', () => {
	it('grow from kilobytes to terabytes, decimal like the limits', () => {
		expect(formatBytes(12_000)).toBe('12 KB');
		expect(formatBytes(48_300_000)).toBe('48.3 MB');
		expect(formatBytes(640_000_000)).toBe('640 MB');
		expect(formatBytes(2_340_000_000)).toBe('2.34 GB');
		expect(formatBytes(48_300_000_000)).toBe('48.3 GB');
		expect(formatBytes(1_500_000_000_000)).toBe('1.50 TB');
	});

	it('use the decimal mark of the language', () => {
		expect(formatBytes(2_340_000_000, 'fr')).toBe('2,34 GB');
	});

	it('say nothing was moved when nothing was', () => {
		expect(formatBytes(0)).toBe('0 MB');
		expect(formatBytes(-5)).toBe('0 MB');
	});
});

describe('durations', () => {
	it('keep the two largest units', () => {
		expect(formatDuration(45)).toBe('45 s');
		expect(formatDuration(600)).toBe('10 min');
		expect(formatDuration(3 * 3600 + 20 * 60 + 40)).toBe('3 h 20 min');
		expect(formatDuration(5 * 3600)).toBe('5 h');
		expect(formatDuration(2 * 86400 + 4 * 3600)).toBe('2 d 4 h');
		expect(formatDuration(3 * 86400)).toBe('3 d');
	});
});
