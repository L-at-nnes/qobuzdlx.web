<script lang="ts">
	import LogPanel from '#lib/components/LogPanel.svelte';
	import { t } from '#lib/i18n/index.svelte.ts';
</script>

<svelte:head>
	<title>{t('log.title')} ? {t('app.name')}</title>
</svelte:head>

<LogPanel />
