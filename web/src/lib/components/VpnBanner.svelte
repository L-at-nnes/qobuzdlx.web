<script lang="ts">
	import { api } from '#lib/api.ts';
	import { locale, t } from '#lib/i18n/index.svelte.ts';
	import { vpn } from '#lib/state/vpn.svelte.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import { bannerKind, place } from '#lib/vpn.ts';
	import Button from './Button.svelte';
	import Icon from './Icon.svelte';

	const kind = $derived(bannerKind(vpn.status));
	const exit = $derived(vpn.status.exit);
	const where = $derived(exit ? place(exit, locale.current) : '');

	// What sticks under the bar takes room: what sticks below it (the menu of the settings, the
	// anchors) keeps clear of it by this much
	let height = $state(0);
	$effect(() => {
		document.documentElement.style.setProperty('--band-height', `${kind ? height : 0}px`);
		return () => document.documentElement.style.removeProperty('--band-height');
	});

	/** Another server, which also starts a VPN that gluetun stopped. */
	async function change() {
		try {
			await vpn.run('change', () => api.vpnChange());
		} catch {
			toast.error(t('vpn.failed'));
		}
	}
</script>

{#if kind}
	<div class="band {kind}" role={kind === 'connected' ? 'status' : 'alert'} bind:offsetHeight={height}>
		<div class="inner">
			<Icon name={kind === 'connected' ? 'shield' : kind === 'connecting' || kind === 'searching' ? 'loader' : 'warning'} size={17} />
			<span class="words">
				{#if kind === 'connected'}
					<strong>{t('vpn.band.connected')}</strong>
					{#if exit}
						<span class="figures">{exit.ip}</span>
						{#if where}<span class="muted">· {where}</span>{/if}
					{/if}
				{:else if kind === 'connecting'}
					<strong>{t('vpn.band.connecting')}</strong>
				{:else if kind === 'searching'}
					<strong>
						{t('vpn.band.searching', {
							attempt: Math.max(1, vpn.status.auto.attempts),
							max: vpn.status.auto.max
						})}
					</strong>
				{:else if kind === 'blocked' && vpn.status.auto.gave_up}
					<strong>{t('vpn.band.gaveup', { max: vpn.status.auto.max })}</strong>
				{:else if kind === 'blocked'}
					<strong>{t('vpn.band.blocked', { ip: exit?.ip ?? '' })}</strong>
				{:else}
					<strong>{t('vpn.band.failed')}</strong>
				{/if}
			</span>
			<span class="actions">
				{#if kind === 'blocked'}
					<Button size="sm" variant="quiet" icon="retry" loading={vpn.busy === 'change'} disabled={vpn.working} onclick={change}>
						{t('vpn.change')}
					</Button>
				{:else if kind === 'failed' && vpn.status.available}
					<Button size="sm" variant="quiet" icon="retry" loading={vpn.busy === 'change'} disabled={vpn.working} onclick={change}>
						{t('vpn.retry')}
					</Button>
				{/if}
				{#if kind !== 'connected' && kind !== 'connecting' && kind !== 'searching'}
					<Button size="sm" variant="ghost" href="/settings#vpn">{t('nav.settings')}</Button>
				{/if}
			</span>
		</div>
	</div>
{/if}

<style>
	/* Under the bar, and kept there: whoever scrolls still sees where the requests come from */
	.band {
		position: sticky;
		top: var(--bar-height);
		z-index: 15;
		border-bottom: 1px solid var(--line-soft);
		font-size: var(--text-sm);
	}

	.inner {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-3);
		width: min(var(--content-width), 100%);
		margin: 0 auto;
		padding: var(--space-2) max(var(--space-4), env(safe-area-inset-right)) var(--space-2)
			max(var(--space-4), env(safe-area-inset-left));
	}

	.words {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		gap: var(--space-2);
		flex: 1 1 14rem;
		min-width: 0;
	}

	.actions {
		display: flex;
		gap: var(--space-2);
	}

	.connected {
		background: var(--success-wash);
	}

	.connected .inner > :global(svg) {
		color: var(--success);
	}

	.connecting,
	.searching {
		background: var(--accent-wash);
	}

	.failed,
	.blocked {
		background: var(--danger-wash);
	}

	.failed .inner > :global(svg),
	.blocked .inner > :global(svg) {
		color: var(--danger);
	}

	.muted {
		color: var(--text-muted);
	}
</style>
