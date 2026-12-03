import { describe, expect, it } from 'vitest';
import type { VpnStatus } from './types';
import { bannerKind, place } from './vpn';

function status(change: Partial<VpnStatus>): VpnStatus {
	return {
		available: true,
		enabled: true,
		phase: 'connected',
		failure: null,
		server: 'node-1.example.net',
		exit: null,
		qobuz: null,
		auto: { enabled: true, searching: false, attempts: 0, max: 100, gave_up: false },
		...change
	};
}

describe('the band of the VPN', () => {
	it('is not there when the VPN is off', () => {
		expect(bannerKind(status({ enabled: false, phase: 'off' }))).toBeNull();
	});

	it('is not there either when there is no gluetun and the VPN was never on', () => {
		expect(bannerKind(status({ available: false, enabled: false, phase: 'off', server: null }))).toBeNull();
	});

	it('says it is connecting, connected, or failed', () => {
		expect(bannerKind(status({ phase: 'connecting' }))).toBe('connecting');
		expect(bannerKind(status({ phase: 'connected' }))).toBe('connected');
		expect(bannerKind(status({ phase: 'failed', failure: 'unreachable' }))).toBe('failed');
		expect(bannerKind(status({ phase: 'failed', failure: 'stopped' }))).toBe('failed');
	});

	it('says it is looking for an address Qobuz accepts, while it does', () => {
		const looking = status({
			qobuz: { verdict: 'blocked', age_seconds: 3 },
			auto: { enabled: true, searching: true, attempts: 3, max: 100, gave_up: false }
		});
		expect(bannerKind(looking)).toBe('searching');
		expect(bannerKind({ ...looking, phase: 'connecting' })).toBe('searching');
	});

	it('goes back to saying the address is refused once it gave up', () => {
		const gaveUp = status({
			qobuz: { verdict: 'blocked', age_seconds: 3 },
			auto: { enabled: true, searching: false, attempts: 100, max: 100, gave_up: true }
		});
		expect(bannerKind(gaveUp)).toBe('blocked');
	});

	it('says Qobuz refuses the address when the test of Qobuz was turned away', () => {
		const blocked = status({ qobuz: { verdict: 'blocked', age_seconds: 3 } });
		expect(bannerKind(blocked)).toBe('blocked');
		expect(bannerKind(status({ qobuz: { verdict: 'reachable', age_seconds: 3 } }))).toBe('connected');
	});
});

describe('the place of the exit', () => {
	const named = { ip: '203.0.113.9', country: 'France', region: 'Provence', city: 'Marseille', network: null };

	it('keeps the name of the country gluetun gives', () => {
		expect(place(named, 'en')).toBe('Marseille, France');
	});

	it('says a country code in the language of the page', () => {
		const coded = { ...named, country: 'CH', city: 'Zurich' };
		expect(place(coded, 'en')).toBe('Zurich, Switzerland');
		expect(place(coded, 'fr')).toBe('Zurich, Suisse');
	});

	it('keeps what is known when something is missing', () => {
		expect(place({ ...named, city: null }, 'en')).toBe('France');
		expect(place({ ...named, city: null, country: null }, 'en')).toBe('');
	});
});
