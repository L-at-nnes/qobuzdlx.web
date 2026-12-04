<script lang="ts">
	import Button from '#lib/components/Button.svelte';
	import SignInForm from '#lib/components/SignInForm.svelte';
	import { t } from '#lib/i18n/index.svelte.ts';
	import { app } from '#lib/state/app.svelte.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import Section from './Section.svelte';

	let signingOut = $state(false);
	let forgetting = $state(false);

	async function forgetPassword() {
		forgetting = true;
		try {
			await app.forgetPassword();
			toast.show(t('settings.account.passwordForgotten'));
		} catch {
			toast.error(t('settings.account.passwordForgetFailed'));
		} finally {
			forgetting = false;
		}
	}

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
		<p class="renewal">
			{app.renewsItself ? t('settings.account.renews') : t('settings.account.doesNotRenew')}
		</p>
		{#if app.renewsItself}
			<div><Button variant="quiet" icon="trash" loading={forgetting} onclick={forgetPassword}>{t('settings.account.forgetPassword')}</Button></div>
		{/if}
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

	.renewal {
		max-width: 38rem;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}

	.name {
		font-family: var(--font-content);
		font-size: var(--text-md);
		font-weight: 500;
	}
</style>
