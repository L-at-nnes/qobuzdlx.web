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

	async function act(action: 'change' | 'switch') {
		try {
			await vpn.run(action, () => (action === 'change' ? api.vpnChange() : api.vpnSwitch(true)));
		} catch {
			toast.error(t('vpn.failed'));
		}
	}
</script>

{#if kind}
	<div class="band {kind}" role={kind === 'connected' ? 'status' : 'alert'}>
		<div class="inner">
			<Icon name={kind === 'connected' ? 'shield' : kind === 'connecting' ? 'loader' : 'warning'} size={17} />
			<span class="words">
				{#if kind === 'connected'}
					<strong>{t('vpn.band.connected')}</strong>
					{#if exit}
						<span class="figures">{exit.ip}</span>
						{#if where}<span class="muted">· {where}</span>{/if}
					{/if}
				{:else if kind === 'connecting'}
					<strong>{t('vpn.band.connecting')}</strong>
				{:else if kind === 'blocked'}
					<strong>{t('vpn.band.blocked', { ip: exit?.ip ?? '' })}</strong>
				{:else}
					<strong>{t('vpn.band.failed')}</strong>
				{/if}
			</span>
			<span class="actions">
				{#if kind === 'blocked'}
					<Button size="sm" variant="quiet" icon="retry" loading={vpn.busy === 'change'} onclick={() => act('change')}>
						{t('vpn.change')}
					</Button>
				{:else if kind === 'failed'}
					<Button size="sm" variant="quiet" icon="retry" loading={vpn.busy === 'switch'} onclick={() => act('switch')}>
						{t('vpn.retry')}
					</Button>
				{/if}
				{#if kind !== 'connected' && kind !== 'connecting'}
					<Button size="sm" variant="ghost" href="/settings#vpn">{t('nav.settings')}</Button>
				{/if}
			</span>
		</div>
	</div>
{/if}

<style>
	.band {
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

	.connecting {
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
