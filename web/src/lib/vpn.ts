import type { VpnExit, VpnStatus } from './types';

/** What the band at the top of the page says about the VPN. `null`: nothing, the VPN is off. */
export type BannerKind = 'connected' | 'connecting' | 'searching' | 'failed' | 'blocked';

export function bannerKind(status: VpnStatus): BannerKind | null {
	if (!status.enabled) return null;
	// Looking for an address Qobuz accepts: that is what is going on, whatever the tunnel is doing
	if (status.auto.searching) return 'searching';
	if (status.phase === 'connecting') return 'connecting';
	if (status.phase === 'failed' || status.phase === 'off') return 'failed';
	// Connected, but Qobuz turned the test away: the address of this server is refused
	return status.qobuz?.verdict === 'blocked' ? 'blocked' : 'connected';
}

/**
 * "Zurich, Switzerland". gluetun gives the name of the country; a two letter code is said in the
 * language of the page.
 */
export function place(exit: VpnExit, language: string): string {
	let country = exit.country;
	if (country && /^[A-Za-z]{2}$/.test(country)) {
		try {
			country = new Intl.DisplayNames([language], { type: 'region' }).of(country) ?? country;
		} catch {
			// A code the browser does not know stays as it is
		}
	}
	return [exit.city, country].filter(Boolean).join(', ');
}
