<script lang="ts">
	import { LOG_EXPORT_URL, api } from '#lib/api.ts';
	import { formatJournalDate } from '#lib/format.ts';
	import { describeLog, t } from '#lib/i18n/index.svelte.ts';
	import { downloads } from '#lib/state/downloads.svelte.ts';
	import Button from './Button.svelte';

	let list = $state<HTMLElement>();
	let follow = true;

	// Keeps the end of the log in view while the reader has not scrolled away from it
	$effect(() => {
		void downloads.log.length;
		if (follow && list) list.scrollTop = list.scrollHeight;
	});

	function onscroll() {
		if (list) follow = list.scrollHeight - list.scrollTop - list.clientHeight < 24;
	}

	async function clear() {
		await api.clearLog();
		downloads.clearLocalLog();
	}
</script>

<section class="log" aria-labelledby="log-title">
	<div class="head">
		<h1 id="log-title">{t('log.title')}</h1>
		<div class="tools">
			<Button size="sm" variant="ghost" icon="download" href={LOG_EXPORT_URL} download>
				{t('log.export')}
			</Button>
			<Button size="sm" variant="ghost" icon="trash" onclick={clear} disabled={downloads.log.length === 0}>
				{t('log.clear')}
			</Button>
		</div>
	</div>

	{#if downloads.log.length === 0}
		<p class="muted empty">{t('log.empty')}</p>
	{:else}
		<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
		<div class="lines" bind:this={list} {onscroll} role="region" tabindex="0" aria-label={t('log.title')}>
			<ol>
				{#each downloads.log as line (line.seq)}
					<li class="line {line.level}" class:header={line.event === 'item_started'}>
						{#if line.at !== undefined}
							<time class="figures" datetime={new Date(line.at * 1000).toISOString()}>
								{formatJournalDate(line.at)}
							</time>
						{/if}
						{describeLog(line)}
					</li>
				{/each}
			</ol>
		</div>
	{/if}
</section>

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}

	.tools {
		display: flex;
		gap: var(--space-1);
	}

	.empty {
		padding: var(--space-3) 0;
		font-size: var(--text-sm);
	}

	.lines {
		max-height: 65dvh;
		overflow: auto;
		margin-top: var(--space-3);
		padding: var(--space-3);
		border: 1px solid var(--line-soft);
		border-radius: var(--radius-md);
		background: var(--sunken);
		font-size: var(--text-sm);
		line-height: 1.55;
	}

	.line {
		overflow-wrap: anywhere;
		color: var(--text-muted);
	}

	time {
		margin-right: var(--space-2);
		white-space: nowrap;
		color: var(--text-faint);
	}

	.header {
		margin-top: var(--space-2);
		font-weight: 700;
		color: var(--text);
	}

	.header:first-child {
		margin-top: 0;
	}

	.line.errors {
		color: var(--danger);
	}

	.line.detailed {
		color: var(--text-faint);
	}
</style>
