<script lang="ts">
	import { ApiError, api } from '#lib/api.ts';
	import Button from '#lib/components/Button.svelte';
	import ConfirmButton from '#lib/components/ConfirmButton.svelte';
	import Icon from '#lib/components/Icon.svelte';
	import Switch from '#lib/components/Switch.svelte';
	import TextField from '#lib/components/TextField.svelte';
	import { locale, t } from '#lib/i18n/index.svelte.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import { vpn } from '#lib/state/vpn.svelte.ts';
	import { bannerKind, place } from '#lib/vpn.ts';
	import { formatAge } from '#lib/format.ts';
	import Section from './Section.svelte';

	const status = $derived(vpn.status);
	const servers = $derived(vpn.overview.servers);
	const kind = $derived(bannerKind(status));
	const exit = $derived(status.exit);

	let enabled = $state(vpn.status.enabled);
	let name = $state('');
	let config = $state('');
	let error = $state('');
	let adding = $state(false);

	// What the server says is the truth: the switch follows it
	$effect(() => {
		const actual = status.enabled;
		if (vpn.busy === null) enabled = actual;
	});

	function explain(failure: unknown): string {
		if (failure instanceof ApiError && failure.code === 'invalid_vpn_config') return failure.message;
		if (failure instanceof ApiError && failure.code === 'too_many_vpn_servers') return failure.message;
		return t('vpn.failed');
	}

	async function toggle(next: boolean) {
		try {
			await vpn.run('switch', () => api.vpnSwitch(next));
		} catch {
			toast.error(t('vpn.failed'));
			enabled = status.enabled;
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

	async function add(event: SubmitEvent) {
		event.preventDefault();
		error = '';
		adding = true;
		try {
			vpn.adopt(await api.vpnAddServer(config, name));
			config = '';
			name = '';
			toast.show(t('vpn.added'));
		} catch (failure) {
			error = explain(failure);
		} finally {
			adding = false;
		}
	}

	async function remove(id: string) {
		try {
			vpn.adopt(await api.vpnRemoveServer(id));
		} catch {
			toast.error(t('vpn.failed'));
		}
	}

	async function choose(id: string) {
		try {
			await vpn.run('change', () => api.vpnChooseServer(id));
		} catch {
			toast.error(t('vpn.failed'));
		}
	}
</script>

<Section id="vpn" title={t('settings.vpn')} lead={t('vpn.lead')}>
	{#if servers.length > 0}
		<Switch
			bind:checked={enabled}
			label={t('vpn.use')}
			hint={t('vpn.use.hint')}
			disabled={vpn.working}
			onchange={toggle}
		/>
	{/if}

	{#if status.enabled}
		<div class="state {kind ?? ''}" role="status">
			<p class="headline">
				<Icon name={kind === 'connected' ? 'shield' : kind === 'connecting' ? 'loader' : 'warning'} size={18} />
				<strong>
					{#if kind === 'connected'}{t('vpn.state.connected')}
					{:else if kind === 'connecting'}{t('vpn.state.connecting')}
					{:else if kind === 'blocked'}{t('vpn.state.blocked')}
					{:else}{t('vpn.state.failed')}{/if}
				</strong>
			</p>

			{#if status.failure && kind === 'failed'}
				<p class="meta">{t(`vpn.failure.${status.failure}` as 'vpn.failure.handshake')}</p>
			{/if}
			{#if kind === 'blocked'}
				<p class="meta">{t('vpn.blocked.explain')}</p>
			{/if}

			{#if status.server || exit || status.qobuz}
				<dl>
					{#if status.server}
						<dt>{t('vpn.server')}</dt>
						<dd>{status.server.name} <span class="muted figures">· {status.server.endpoint}</span></dd>
					{/if}
					{#if exit}
						<dt>{status.phase === 'connected' ? t('vpn.ip') : t('vpn.ip.last')}</dt>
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
					{#if status.phase === 'connected'}
						{#if status.handshake_age_seconds !== null}
							<dt>{t('vpn.handshake')}</dt>
							<dd class="figures">{t('vpn.seconds', { count: status.handshake_age_seconds })}</dd>
						{/if}
						{#if status.connected_seconds !== null}
							<dt>{t('vpn.connectedFor')}</dt>
							<dd class="figures">{formatAge(status.connected_seconds)}</dd>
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
				<Button variant="quiet" icon="retry" loading={vpn.busy === 'change'} disabled={vpn.working} onclick={change}>
					{servers.length > 1 ? t('vpn.change') : t('vpn.reconnect')}
				</Button>
				<Button variant="quiet" icon="globe" loading={vpn.busy === 'test'} disabled={vpn.working} onclick={test}>
					{t('vpn.test')}
				</Button>
			</div>
		</div>
	{/if}

	{#if servers.length > 0}
		<ul class="servers" aria-label={t('vpn.servers')}>
			{#each servers as server (server.id)}
				<li>
					<span class="what">
						<span class="title">{server.name}</span>
						<span class="meta figures">{server.endpoint} · {server.address}</span>
					</span>
					{#if vpn.overview.selected === server.id}
						<span class="inuse"><Icon name="check" size={15} />{t('vpn.inUse')}</span>
					{:else}
						<Button size="sm" variant="quiet" disabled={vpn.working} onclick={() => choose(server.id)}>
							{t('vpn.use.server')}
						</Button>
					{/if}
					<ConfirmButton
						label={t('common.remove')}
						question={t('vpn.remove.question')}
						confirmLabel={t('common.remove')}
						icon="trash"
						onconfirm={() => remove(server.id)}
					/>
				</li>
			{/each}
		</ul>
	{/if}

	<form onsubmit={add}>
		<h3>{t('vpn.add')}</h3>
		<TextField label={t('vpn.add.name')} bind:value={name} autocomplete="off" />
		<div class="field">
			<label for="vpn-config">{t('vpn.add.config')}</label>
			<textarea
				id="vpn-config"
				bind:value={config}
				rows="8"
				spellcheck="false"
				autocomplete="off"
				autocapitalize="off"
				placeholder={'[Interface]\nPrivateKey = …\nAddress = 10.2.0.2/32\nDNS = 10.2.0.1\n\n[Peer]\nPublicKey = …\nAllowedIPs = 0.0.0.0/0\nEndpoint = 203.0.113.7:51820'}
				aria-invalid={error ? 'true' : undefined}
				aria-describedby="vpn-config-hint"
			></textarea>
			<p class="hint" id="vpn-config-hint">{t('vpn.add.hint')}</p>
			{#if error}
				<p class="error" role="alert">
					<Icon name="warning" size={15} />
					<span>{error}</span>
				</p>
			{/if}
		</div>
		<div>
			<Button type="submit" variant="quiet" icon="upload" loading={adding} disabled={!config.trim()}>
				{t('vpn.add.submit')}
			</Button>
		</div>
	</form>
</Section>

<style>
	.state {
		display: grid;
		gap: var(--space-3);
		padding: var(--space-4);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
	}

	.state.connected {
		background: var(--success-wash);
	}

	.state.connecting {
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

	.servers {
		display: grid;
		gap: var(--space-2);
	}

	.servers li {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3);
		border: 1px solid var(--line-soft);
		border-radius: var(--radius-md);
	}

	.what {
		display: grid;
		flex: 1 1 14rem;
		min-width: 0;
	}

	.title {
		font-weight: 600;
	}

	.inuse {
		display: inline-flex;
		align-items: center;
		gap: var(--space-1);
		color: var(--success);
		font-size: var(--text-sm);
		font-weight: 600;
	}

	form {
		display: grid;
		gap: var(--space-3);
	}

	h3 {
		font-size: var(--text-md);
	}

	.field {
		display: grid;
		gap: var(--space-1);
	}

	label {
		font-size: var(--text-sm);
		font-weight: 600;
	}

	textarea {
		width: 100%;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
		background: var(--sunken);
		color: var(--text);
		font-family: var(--font-mono, ui-monospace, monospace);
		font-size: var(--text-sm);
		resize: vertical;
	}

	textarea::placeholder {
		color: var(--text-faint);
	}

	textarea:focus-visible {
		border-color: var(--accent);
	}

	textarea[aria-invalid='true'] {
		border-color: var(--danger);
	}

	.hint {
		font-size: var(--text-sm);
		color: var(--text-muted);
		text-wrap: pretty;
	}

	.error {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		font-size: var(--text-sm);
		color: var(--danger);
	}
</style>
