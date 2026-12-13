<script lang="ts">
	import { formatBytes } from '#lib/format.ts';
	import { locale, t } from '#lib/i18n/index.svelte.ts';
	import { type Grain, heights, type Metric } from '#lib/stats.ts';
	import type { StatsBar } from '#lib/types.ts';

	let {
		bars,
		grain,
		metric = 'bytes',
		limit = 0,
		label
	}: {
		bars: StatsBar[];
		grain: Grain;
		/** What a bar stands for; the volume by default. */
		metric?: Metric;
		/** The daily limit in bytes, drawn across days. `0`: none. */
		limit?: number;
		/** Names the chart for assistive technology. */
		label: string;
	} = $props();

	// A limit is a line only where a bar is a day of volume: an hour, or a count, is not what it measures
	const ceiling = $derived(grain === 'day' && metric === 'bytes' ? limit : 0);
	const tall = $derived(heights(bars, ceiling, metric));
	const top = $derived(Math.max(ceiling, ...bars.map((bar) => bar[metric])));
	const empty = $derived(bars.every((bar) => bar[metric] === 0));

	function figure(value: number): string {
		return metric === 'bytes' ? formatBytes(value, locale.current) : value.toLocaleString(locale.current);
	}

	/** The hour or the day that is going on is drawn darker; a day gone by has none. */
	function going(bar: StatsBar): boolean {
		const seconds = Date.now() / 1000;
		return seconds >= bar.at && seconds < bar.at + (grain === 'hour' ? 3600 : 86_400);
	}

	function when(at: number): string {
		const date = new Date(at * 1000);
		return grain === 'hour'
			? date.toLocaleTimeString(locale.current, { hour: 'numeric', minute: '2-digit' })
			: date.toLocaleDateString(locale.current, { day: 'numeric', month: 'short' });
	}

	/** What a bar says, in words, for a pointer and for a screen reader. */
	function said(bar: StatsBar): string {
		return t('stats.chart.bar', {
			when: when(bar.at),
			volume: formatBytes(bar.bytes, locale.current),
			albums: t('row.albums', { count: bar.albums }),
			tracks: t('stats.qualities.tracks', { count: bar.tracks })
		});
	}
</script>

<figure>
	<div class="plot">
		<span class="scale figures" aria-hidden="true">{top > 0 ? figure(top) : ''}</span>
		<ol class="bars" aria-label={label}>
			{#each bars as bar, index (bar.at)}
				<li class:going={going(bar)} title={said(bar)}>
					<span class="column" style:height="{Math.max(tall[index], bar[metric] > 0 ? 2 : 0)}%"></span>
					<span class="said">{said(bar)}</span>
				</li>
			{/each}
		</ol>
		{#if ceiling > 0 && top > 0}
			<span class="limit" style:bottom="{(ceiling / top) * 100}%" aria-hidden="true">
				<span class="figures">{t('stats.chart.limit')} · {formatBytes(ceiling, locale.current)}</span>
			</span>
		{/if}
		{#if empty}
			<p class="nothing">{t('stats.chart.empty')}</p>
		{/if}
	</div>
	<div class="axis figures" aria-hidden="true">
		<span>{when(bars[0]?.at ?? 0)}</span>
		<span>{when(bars.at(-1)?.at ?? 0)}</span>
	</div>
</figure>

<style>
	figure {
		display: grid;
		margin: 0;
		gap: var(--space-2);
	}

	.plot {
		position: relative;
		height: 9.5rem;
		border-bottom: 1px solid var(--line);
	}

	.scale {
		position: absolute;
		top: 0;
		left: 0;
		z-index: 1;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}

	.bars {
		display: flex;
		align-items: flex-end;
		gap: 3px;
		height: 100%;
		margin: 0;
		padding: 0;
		list-style: none;
	}

	li {
		position: relative;
		display: flex;
		align-items: flex-end;
		flex: 1 1 0;
		min-width: 0;
		height: 100%;
	}

	.column {
		display: block;
		width: 100%;
		border-radius: 2px 2px 0 0;
		background: color-mix(in oklch, var(--accent) 45%, var(--surface));
		transition: height 400ms var(--ease-out);
	}

	li.going .column {
		background: var(--accent);
	}

	li:hover .column {
		background: var(--accent-strong);
	}

	.said {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}

	.limit {
		position: absolute;
		left: 0;
		right: 0;
		border-top: 1px dashed var(--warning);
		pointer-events: none;
	}

	.limit span {
		position: absolute;
		right: 0;
		bottom: 2px;
		padding-left: var(--space-2);
		background: var(--surface);
		font-size: var(--text-xs);
		color: var(--warning);
	}

	.nothing {
		position: absolute;
		inset: 0;
		display: grid;
		place-items: center;
		margin: 0;
		font-size: var(--text-sm);
		color: var(--text-muted);
	}

	.axis {
		display: flex;
		justify-content: space-between;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}

	@media (prefers-reduced-motion: reduce) {
		.column {
			transition: none;
		}
	}
</style>
