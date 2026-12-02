<script lang="ts">
	import { t } from '#lib/i18n/index.svelte.ts';
	import AuthLayout from './AuthLayout.svelte';
	import Button from './Button.svelte';
	import SignInForm from './SignInForm.svelte';
</script>

<AuthLayout title={t('signin.title')} lead={t('signin.lead')}>
	<SignInForm />

	<nav class="elsewhere" aria-label={t('nav.label')}>
		<Button variant="ghost" size="sm" icon="queue" href="/downloads">{t('nav.downloads')}</Button>
		<Button variant="ghost" size="sm" icon="settings" href="/settings#account">{t('nav.settings')}</Button>
	</nav>
</AuthLayout>

<style>
	.elsewhere {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: var(--space-2);
		padding-top: var(--space-3);
		border-top: 1px solid var(--line-soft);
	}
</style>
