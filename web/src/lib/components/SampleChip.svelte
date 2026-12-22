<script lang="ts">
	import { t } from '#lib/i18n/index.svelte.ts';
</script>

<span class="chip" title={t('row.sample.title')}>{t('row.sample')}</span>

<style>
	.chip {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		height: 22px;
		padding: 0 var(--space-2);
		border-radius: 999px;
		border: 1px solid var(--line);
		color: var(--text-muted);
		font-size: var(--text-xs);
		font-weight: 600;
		white-space: nowrap;
	}
</style>
