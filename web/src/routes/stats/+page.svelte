<script lang="ts">
	import { api } from '#lib/api.ts';
	import EmptyState from '#lib/components/EmptyState.svelte';
	import Icon from '#lib/components/Icon.svelte';
	import ProgressBar from '#lib/components/ProgressBar.svelte';
	import Segmented from '#lib/components/Segmented.svelte';
	import StatsChart from '#lib/components/StatsChart.svelte';
	import { formatBytes, formatDuration, formatSpeed } from '#lib/format.ts';
	import { locale, t, type Key } from '#lib/i18n/index.svelte.ts';
	import { barsFor, holdsOf, type Metric, PERIODS, type Period, share } from '#lib/stats.ts';
	import type { StatsReport } from '#lib/types.ts';

	/** How often the figures are read again: the speed is live, the rest moves slowly. */
	const REFRESH_MS = 4000;

	let report = $state<StatsReport | null>(null);
	let failed = $state(false);
	let period = $state<Period>('today');
	let metric = $state<Metric>('bytes');

	const CHART_TITLES: Record<Metric, Record<'hour' | 'day', Key>> = {
		bytes: { hour: 'stats.chart.hour', day: 'stats.chart.day' },
		albums: { hour: 'stats.chart.albums.hour', day: 'stats.chart.albums.day' },
		tracks: { hour: 'stats.chart.tracks.hour', day: 'stats.chart.tracks.day' }
	};

	$effect(() => {
		let stopped = false;
		async function read() {
			try {
				const next = await api.stats();
				if (stopped) return;
				report = next;
				failed = false;
			} catch {
				if (!stopped) failed = true;
			}
		}
		void read();
		const timer = setInterval(() => void read(), REFRESH_MS);
		return () => {
			stopped = true;
			clearInterval(timer);
		};
	});

	const language = $derived(locale.current);
	const summary = $derived(report ? report[period] : null);
	const chart = $derived(report ? barsFor(report, period) : null);
	const holds = $derived(summary ? holdsOf(summary) : []);

	/** The reasons are in the catalogue; one a newer server knows is shown as it is named. */
	function holdName(reason: string): string {
		return t(`stats.hold.${reason}` as Key) === `stats.hold.${reason}` ? reason : t(`stats.hold.${reason}` as Key);
	}

	function holdHint(reason: string): string {
		const key = `stats.hold.${reason}.hint` as Key;
		const text = t(key);
		return text === key ? '' : text;
	}

	const nowLine = $derived.by(() => {
		if (!report) return '';
		const { live } = report;
		if (live.bytes_per_second > 0) {
			return t('stats.now.receiving', { speed: formatSpeed(live.bytes_per_second, language) });
		}
		if (live.wait) {
			const reason = live.wait.condition ? `break_${live.wait.condition}` : live.wait.reason;
			return t('stats.now.waiting', { reason: holdName(reason).toLowerCase() });
		}
		return t('stats.now.idle');
	});

	const volumeNote = $derived(
		report?.limits.next_reset_at && report.limits.used_bytes > 0
			? t('stats.limits.volumeReset', {
					time: new Date(report.limits.next_reset_at * 1000).toLocaleTimeString(language, {
						timeStyle: 'short'
					})
				})
			: ''
	);

	const sinceDate = $derived(
		report?.since
			? new Date(report.since * 1000).toLocaleDateString(language, { dateStyle: 'long' })
			: ''
	);

	const qualities = $derived(
		report
			? Object.entries(report.qualities)
					.map(([name, total]) => ({ name, ...total }))
					.sort((a, b) => b.tracks - a.tracks)
			: []
	);
	const qualityTracks = $derived(qualities.reduce((sum, quality) => sum + quality.tracks, 0));

	const figures = $derived.by(() => {
		if (!summary) return [];
		const average = (total: number, count: number) => (count > 0 ? formatBytes(total / count, language) : '–');
		return [
			{ label: t('stats.figure.volume'), value: formatBytes(summary.bytes, language) },
			{ label: t('stats.figure.tracks'), value: String(summary.tracks) },
			{ label: t('stats.figure.albums'), value: String(summary.albums) },
			{ label: t('stats.figure.perAlbum'), value: average(summary.bytes, summary.albums) },
			{ label: t('stats.figure.perTrack'), value: average(summary.bytes, summary.tracks) },
			{
				label: t('stats.figure.speed'),
				value: formatSpeed(summary.average_bps, language) || '–',
				hint: t('stats.figure.speedHint')
			},
			{ label: t('stats.figure.peak'), value: formatSpeed(summary.peak_bps, language) || '–' },
			{
				label: t('stats.figure.active'),
				value: summary.active_seconds > 0 ? formatDuration(summary.active_seconds) : '–'
			},
			{
				label: t('stats.figure.skipped'),
				value: String(summary.skipped),
				hint: t('stats.figure.skippedHint')
			},
			{ label: t('stats.figure.failed'), value: String(summary.failed) }
		];
	});
</script>

<svelte:head>
	<title>{t('stats.title')} · {t('app.name')}</title>
</svelte:head>

<div class="page">
	<div class="heading">
		<h1>{t('stats.title')}</h1>
		<Segmented
			bind:value={period}
			label={t('stats.period.label')}
			options={PERIODS.map((value) => ({ value, label: t(`stats.period.${value}` as Key) }))}
		/>
	</div>

	{#if !report}
		<p class="muted" role="status">{failed ? t('stats.error') : t('stats.loading')}</p>
	{:else if summary && chart}
		<p class="now" role="status">
			<Icon name={report.live.bytes_per_second > 0 ? 'download' : report.live.wait ? 'clock' : 'pause'} size={17} />
			<span class="figures">{nowLine}</span>
		</p>

		<section aria-labelledby="limits-title">
			<h2 id="limits-title">{t('stats.limits.title')}</h2>
			<p class="lead muted">{t('stats.limits.lead')}</p>
			<div class="gauges">
				<div class="gauge">
					<div class="line">
						<span>{t('stats.limits.volume')}</span>
						<span class="figures">
							{report.limits.daily_limit_bytes > 0
								? t('stats.limits.volumeOf', {
										used: formatBytes(report.limits.used_bytes, language),
										limit: formatBytes(report.limits.daily_limit_bytes, language)
									})
								: t('stats.limits.volumeFree', { used: formatBytes(report.limits.used_bytes, language) })}
						</span>
					</div>
					{#if report.limits.daily_limit_bytes > 0}
						<ProgressBar
							value={share(report.limits.used_bytes, report.limits.daily_limit_bytes)}
							label={t('stats.limits.volume')}
						/>
					{/if}
					{#if volumeNote}<p class="note muted">{volumeNote}</p>{/if}
				</div>

				<div class="gauge">
					<div class="line">
						<span>{t('stats.limits.hour')}</span>
						<span class="figures">
							{report.limits.tracks_per_hour > 0
								? t('stats.limits.hourOf', {
										count: report.limits.tracks_last_hour,
										limit: report.limits.tracks_per_hour
									})
								: t('stats.limits.hourFree', { count: report.limits.tracks_last_hour })}
						</span>
					</div>
					{#if report.limits.tracks_per_hour > 0}
						<ProgressBar
							value={share(report.limits.tracks_last_hour, report.limits.tracks_per_hour)}
							label={t('stats.limits.hour')}
						/>
					{/if}
				</div>

				<div class="gauge">
					<div class="line">
						<span>{t('stats.limits.day')}</span>
						<span class="figures">
							{report.limits.ultra_patient
								? t('stats.limits.dayUltra', { count: report.limits.tracks_last_day })
								: t('stats.limits.dayFree', { count: report.limits.tracks_last_day })}
						</span>
					</div>
					{#if report.limits.ultra_patient}
						<ProgressBar
							value={share(report.limits.tracks_last_day, 80)}
							label={t('stats.limits.day')}
						/>
					{/if}
				</div>
			</div>
		</section>

		<section aria-labelledby="chart-title">
			<h2 id="chart-title">{t(CHART_TITLES[metric][chart.grain])}</h2>
			<div class="chart-head">
				<p class="lead muted">
					{chart.grain === 'hour'
						? t('stats.chart.hourHint')
						: t(metric === 'bytes' ? 'stats.chart.dayHint' : 'stats.chart.dayHintCount')}
				</p>
				<Segmented
					bind:value={metric}
					label={t('stats.chart.metric')}
					options={[
						{ value: 'bytes', label: t('stats.figure.volume') },
						{ value: 'albums', label: t('stats.figure.albums') },
						{ value: 'tracks', label: t('stats.figure.tracks') }
					]}
				/>
			</div>
			<StatsChart
				bars={chart.bars}
				grain={chart.grain}
				{metric}
				limit={report.limits.daily_limit_bytes}
				label={t(CHART_TITLES[metric][chart.grain])}
			/>
		</section>

		<section aria-labelledby="figures-title">
			<h2 id="figures-title">{t('stats.figures.title')}</h2>
			<dl class="figures-grid">
				{#each figures as figure (figure.label)}
					<div title={figure.hint}>
						<dt>{figure.label}</dt>
						<dd class="figures">{figure.value}</dd>
					</div>
				{/each}
			</dl>
		</section>

		<section aria-labelledby="holds-title">
			<h2 id="holds-title">{t('stats.holds.title')}</h2>
			<p class="lead muted">{t('stats.holds.lead')}</p>
			{#if holds.length === 0}
				<p class="muted">{t('stats.holds.none')}</p>
			{:else}
				<ul class="holds">
					{#each holds as hold (hold.reason)}
						<li>
							<div class="what">
								<span class="name">{holdName(hold.reason)}</span>
								{#if holdHint(hold.reason)}<span class="hint muted">{holdHint(hold.reason)}</span>{/if}
							</div>
							<div class="how figures">
								<span class="time">{formatDuration(hold.seconds)}</span>
								<span class="muted">{t('stats.holds.count', { count: hold.count })}</span>
							</div>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<section aria-labelledby="qualities-title">
			<h2 id="qualities-title">{t('stats.qualities.title')}</h2>
			<p class="lead muted">{t('stats.qualities.lead')}</p>
			{#if qualities.length === 0}
				<EmptyState icon="disc" title={t('stats.sinceNone')} text="" />
			{:else}
				<ul class="qualities">
					{#each qualities as quality (quality.name)}
						<li>
							<div class="line">
								<span>{quality.name}</span>
								<span class="figures muted">
									{t('stats.qualities.tracks', { count: quality.tracks })} · {formatBytes(quality.bytes, language)}
								</span>
							</div>
							<ProgressBar value={share(quality.tracks, qualityTracks)} label={quality.name} tone="quiet" />
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<p class="since muted">{sinceDate ? t('stats.since', { date: sinceDate }) : t('stats.sinceNone')}</p>
	{/if}
</div>

<style>
	.page {
		display: grid;
		/* Without the bound, the eight periods would widen the page instead of scrolling */
		grid-template-columns: minmax(0, 1fr);
		gap: var(--space-6);
	}

	.heading {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		margin-bottom: calc(var(--space-3) * -1);
	}

	section {
		display: grid;
		gap: var(--space-3);
		align-content: start;
	}

	h2 {
		font-family: var(--font-ui);
		font-size: var(--text-sm);
		font-weight: 600;
		padding-bottom: var(--space-2);
		border-bottom: 1px solid var(--line);
	}

	.chart-head {
		display: flex;
		flex-wrap: wrap;
		align-items: flex-start;
		justify-content: space-between;
		gap: var(--space-3);
	}

	.lead {
		max-width: 62ch;
		font-size: var(--text-sm);
	}

	.now {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin: 0;
		color: var(--text-muted);
	}

	.gauges {
		display: grid;
		gap: var(--space-4);
	}

	.gauge {
		display: grid;
		gap: var(--space-2);
	}

	.line {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-1) var(--space-4);
		font-size: var(--text-sm);
	}

	.line > span:last-child {
		text-align: right;
	}

	.note {
		margin: 0;
		font-size: var(--text-xs);
	}

	.figures-grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(11rem, 1fr));
		gap: var(--space-4) var(--space-5);
		margin: 0;
	}

	dt {
		font-size: var(--text-xs);
		color: var(--text-muted);
	}

	dd {
		margin: 0;
		font-size: var(--text-lg);
		font-weight: 500;
	}

	.holds,
	.qualities {
		display: grid;
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}

	.holds li {
		display: flex;
		flex-wrap: wrap;
		align-items: baseline;
		justify-content: space-between;
		gap: var(--space-1) var(--space-4);
		padding-bottom: var(--space-3);
		border-bottom: 1px solid var(--line-soft);
	}

	.what {
		display: grid;
		gap: 2px;
		flex: 1 1 18rem;
	}

	.name {
		font-weight: 500;
	}

	.hint {
		font-size: var(--text-xs);
	}

	.how {
		display: flex;
		gap: var(--space-3);
		align-items: baseline;
		font-size: var(--text-sm);
	}

	.time {
		font-weight: 500;
	}

	.qualities li {
		display: grid;
		gap: var(--space-2);
	}

	.since {
		margin: 0;
		font-size: var(--text-xs);
	}
</style>
