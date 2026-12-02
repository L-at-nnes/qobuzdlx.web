import { describe, expect, it } from 'vitest';
import type { VpnStatus } from './types';
import { bannerKind, place } from './vpn';

function status(change: Partial<VpnStatus>): VpnStatus {
	return {
		enabled: true,
		phase: 'connected',
		failure: null,
		server: { id: 'a', name: 'Zurich', endpoint: '203.0.113.7:51820' },
		exit: null,
		handshake_age_seconds: 4,
		connected_seconds: 60,
		qobuz: null,
		...change
	};
}

describe('the band of the VPN', () => {
	it('is not there when the VPN is off', () => {
		expect(bannerKind(status({ enabled: false, phase: 'off' }))).toBeNull();
	});

	it('says it is connecting, connected, or failed', () => {
		expect(bannerKind(status({ phase: 'connecting' }))).toBe('connecting');
		expect(bannerKind(status({ phase: 'connected' }))).toBe('connected');
		expect(bannerKind(status({ phase: 'failed', failure: 'handshake' }))).toBe('failed');
	});

	it('says Qobuz refuses the address when the test of Qobuz was turned away', () => {
		const blocked = status({ qobuz: { verdict: 'blocked', age_seconds: 3 } });
		expect(bannerKind(blocked)).toBe('blocked');
		expect(bannerKind(status({ qobuz: { verdict: 'reachable', age_seconds: 3 } }))).toBe('connected');
	});
});

describe('the place of the exit', () => {
	const exit = { ip: '203.0.113.9', country: 'CH', region: 'Zurich', city: 'Zurich', network: null };

	it('names the country in the language of the page', () => {
		expect(place(exit, 'en')).toBe('Zurich, Switzerland');
		expect(place(exit, 'fr')).toBe('Zurich, Suisse');
	});

	it('keeps what is known when something is missing', () => {
		expect(place({ ...exit, city: null }, 'en')).toBe('Switzerland');
		expect(place({ ...exit, city: null, country: null }, 'en')).toBe('');
	});
});
