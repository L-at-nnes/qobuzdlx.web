<script lang="ts">
	import Button from '#lib/components/Button.svelte';
	import SignInForm from '#lib/components/SignInForm.svelte';
	import { t } from '#lib/i18n/index.svelte.ts';
	import { app } from '#lib/state/app.svelte.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import Section from './Section.svelte';

	let signingOut = $state(false);

	async function signOut() {
		signingOut = true;
		try {
			await app.signOut();
			toast.show(t('settings.account.signedOut'));
		} catch {
			toast.error(t('settings.account.signOutFailed'));
		} finally {
			signingOut = false;
		}
	}
</script>

<Section id="account" title={t('settings.account')}>
	{#if app.account}
		<div class="account">
			<span class="name">{app.account.display_name ?? app.account.email ?? ''}</span>
			{#if app.account.plan}
				<span class="meta">{t('settings.account.plan', { plan: app.account.plan })}</span>
			{/if}
		</div>
		<div><Button variant="quiet" icon="logout" loading={signingOut} onclick={signOut}>{t('settings.account.signOut')}</Button></div>
	{:else}
		<SignInForm />
	{/if}
</Section>

<style>
	.account {
		display: grid;
		gap: 2px;
	}

	.name {
		font-family: var(--font-content);
		font-size: var(--text-md);
		font-weight: 500;
	}
</style>
