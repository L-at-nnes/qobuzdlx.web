import { describe, expect, it } from 'vitest';
import { availability } from './availability';

describe('availability', () => {
	it('counts the tracks Qobuz lets through and the samples', () => {
		const tracks = [{ streamable: true }, { streamable: false }, { streamable: true }];
		expect(availability(tracks)).toEqual({ available: 2, total: 3, samples: 1 });
	});

	it('finds nothing missing in a complete album', () => {
		expect(availability([{ streamable: true }, { streamable: true }]).samples).toBe(0);
	});

	it('handles an empty list', () => {
		expect(availability([])).toEqual({ available: 0, total: 0, samples: 0 });
	});
});
