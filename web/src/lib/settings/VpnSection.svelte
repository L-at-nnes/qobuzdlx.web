<script lang="ts">
	import { api } from '#lib/api.ts';
	import Button from '#lib/components/Button.svelte';
	import Icon from '#lib/components/Icon.svelte';
	import Switch from '#lib/components/Switch.svelte';
	import { locale, t } from '#lib/i18n/index.svelte.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import { vpn } from '#lib/state/vpn.svelte.ts';
	import { formatAge } from '#lib/format.ts';
	import { bannerKind, place } from '#lib/vpn.ts';
	import Section from './Section.svelte';

	const status = $derived(vpn.status);
	const kind = $derived(bannerKind(status));
	const exit = $derived(status.exit);
	/** Without a gluetun the section is grey. It stays usable to switch off a VPN that was on. */
	const inactive = $derived(!status.available && !status.enabled);

	let enabled = $state(vpn.status.enabled);
	let auto = $state(vpn.status.auto.enabled);

	// What the server says is the truth: the switch follows it
	$effect(() => {
		const actual = status.enabled;
		const wanted = status.auto.enabled;
		if (vpn.busy === null) {
			enabled = actual;
			auto = wanted;
		}
	});

	async function toggle(next: boolean) {
		try {
			await vpn.run('switch', () => api.vpnSwitch(next));
		} catch {
			toast.error(t('vpn.failed'));
			enabled = status.enabled;
		}
	}

	async function toggleAuto(next: boolean) {
		try {
			await vpn.run('switch', () => api.vpnAuto(next));
		} catch {
			toast.error(t('vpn.failed'));
		}
	}

	async function change() {
		try {
			await vpn.run('change', () => api.vpnChange());
		} catch {
			toast.error(t('vpn.failed'));
		}
	}

	async function test() {
		try {
			await vpn.run('test', () => api.vpnTest());
		} catch {
			toast.error(t('vpn.failed'));
		}
	}
</script>

<Section id="vpn" title={t('settings.vpn')} lead={t('vpn.lead')}>
	<div class="zone" class:inactive>
		<Switch
			bind:checked={enabled}
			label={t('vpn.use')}
			hint={t('vpn.use.hint')}
			disabled={inactive || vpn.working}
			onchange={toggle}
		/>
	</div>

	<div class="zone" class:inactive>
		<Switch
			bind:checked={auto}
			label={t('vpn.auto')}
			hint={t('vpn.auto.hint', { max: status.auto.max })}
			disabled={inactive || vpn.busy !== null}
			onchange={toggleAuto}
		/>
	</div>

	{#if !status.available}
		<div class="setup" role="note">
			<p class="headline">
				<Icon name="info" size={18} />
				<strong>{t('vpn.unavailable.title')}</strong>
			</p>
			<p>{t('vpn.unavailable.text')}</p>
			<pre><code>docker compose -f docker-compose.vpn.yml up -d</code></pre>
			<p class="meta">{t('vpn.unavailable.docs')}</p>
		</div>
	{/if}

	{#if status.enabled}
		<div class="state {kind ?? ''}" role="status">
			<p class="headline">
				<Icon name={kind === 'connected' ? 'shield' : kind === 'connecting' || kind === 'searching' ? 'loader' : 'warning'} size={18} />
				<strong>
					{#if kind === 'connected'}{t('vpn.state.connected')}
					{:else if kind === 'connecting'}{t('vpn.state.connecting')}
					{:else if kind === 'searching'}{t('vpn.state.searching')}
					{:else if kind === 'blocked'}{t('vpn.state.blocked')}
					{:else}{t('vpn.state.failed')}{/if}
				</strong>
			</p>

			{#if status.failure && kind === 'failed'}
				<p class="meta">{t(`vpn.failure.${status.failure}` as 'vpn.failure.stopped')}</p>
			{/if}
			{#if kind === 'searching'}
				<p class="meta">
					{t('vpn.searching.explain', {
						attempt: Math.max(1, status.auto.attempts),
						max: status.auto.max
					})}
				</p>
			{/if}
			{#if kind === 'blocked'}
				<p class="meta">
					{status.auto.gave_up
						? t('vpn.gaveup.explain', { max: status.auto.max })
						: t('vpn.blocked.explain')}
				</p>
			{/if}

			{#if status.server || exit || status.qobuz}
				<dl>
					{#if status.server}
						<dt>{t('vpn.server')}</dt>
						<dd class="figures">{status.server}</dd>
					{/if}
					{#if exit}
						<dt>{t('vpn.ip')}</dt>
						<dd class="figures">{exit.ip}</dd>
						{#if place(exit, locale.current)}
							<dt>{t('vpn.place')}</dt>
							<dd>{place(exit, locale.current)}</dd>
						{/if}
						{#if exit.network}
							<dt>{t('vpn.network')}</dt>
							<dd>{exit.network}</dd>
						{/if}
					{/if}
					{#if status.qobuz}
						<dt>Qobuz</dt>
						<dd class="verdict {status.qobuz.verdict}">
							{t(`vpn.qobuz.${status.qobuz.verdict}` as 'vpn.qobuz.reachable')}
							<span class="muted figures">· {formatAge(status.qobuz.age_seconds)}</span>
						</dd>
					{/if}
				</dl>
			{/if}

			<div class="actions">
				<Button
					variant="quiet"
					icon="retry"
					loading={vpn.busy === 'change'}
					disabled={vpn.working || !status.available}
					onclick={change}
				>
					{t('vpn.change')}
				</Button>
				<Button
					variant="quiet"
					icon="globe"
					loading={vpn.busy === 'test'}
					disabled={vpn.working}
					onclick={test}
				>
					{t('vpn.test')}
				</Button>
			</div>
		</div>
	{/if}
</Section>

<style>
	.inactive {
		opacity: 0.55;
	}

	.setup,
	.state {
		display: grid;
		gap: var(--space-3);
		padding: var(--space-4);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
	}

	.setup {
		background: var(--sunken);
		font-size: var(--text-sm);
	}

	pre {
		overflow-x: auto;
		padding: var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg);
		font-family: var(--font-mono, ui-monospace, monospace);
		font-size: var(--text-sm);
	}

	.state.connected {
		background: var(--success-wash);
	}

	.state.connecting,
	.state.searching {
		background: var(--accent-wash);
	}

	.state.failed,
	.state.blocked {
		background: var(--danger-wash);
	}

	.headline {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}

	.connected .headline :global(svg) {
		color: var(--success);
	}

	.failed .headline :global(svg),
	.blocked .headline :global(svg) {
		color: var(--danger);
	}

	.meta,
	.muted {
		color: var(--text-muted);
		font-size: var(--text-sm);
	}

	dl {
		display: grid;
		grid-template-columns: max-content minmax(0, 1fr);
		gap: var(--space-1) var(--space-4);
		font-size: var(--text-sm);
	}

	dt {
		color: var(--text-muted);
	}

	dd {
		overflow-wrap: anywhere;
	}

	.verdict.reachable {
		color: var(--success);
	}

	.verdict.blocked,
	.verdict.unreachable {
		color: var(--danger);
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
