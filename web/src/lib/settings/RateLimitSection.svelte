<script lang="ts">
	import { onMount } from 'svelte';
	import { api } from '#lib/api.ts';
	import { formatJournalDate } from '#lib/format.ts';
	import BreakCondition from '#lib/components/BreakCondition.svelte';
	import DelayField from '#lib/components/DelayField.svelte';
	import Switch from '#lib/components/Switch.svelte';
	import TextField from '#lib/components/TextField.svelte';
	import { formatNumber, t } from '#lib/i18n/index.svelte.ts';
	import type { DailyUsage, RateLimit, Settings } from '#lib/types.ts';
	import Section from './Section.svelte';

	let { draft = $bindable() }: { draft: Settings } = $props();

	let usage = $state<DailyUsage>();
	let usageUnavailable = $state(false);

	onMount(() => {
		let mounted = true;
		let pending = false;
		async function refresh() {
			if (pending || document.hidden) return;
			pending = true;
			try {
				const latest = await api.dailyUsage();
				if (mounted) {
					usage = latest;
					usageUnavailable = false;
				}
			} catch {
				if (mounted) usageUnavailable = true;
			} finally {
				pending = false;
			}
		}
		void refresh();
		const timer = setInterval(refresh, 15_000);
		document.addEventListener('visibilitychange', refresh);
		return () => {
			mounted = false;
			clearInterval(timer);
			document.removeEventListener('visibilitychange', refresh);
		};
	});

	const usageGigabytes = (bytes: number) => formatNumber(bytes / 1e9, { maximumFractionDigits: 3 });

	/** What a starting point sets: the waits and the breaks. The speed, daily and quiet-hours limits are not part of it. */
	type ProfileLimits = Omit<RateLimit, 'max_speed_mb' | 'daily_limit_gb' | 'quiet_hours'>;

	type Profile = {
		id: 'light' | 'careful' | 'patient' | 'ultra';
		parallel: number;
		limits: ProfileLimits;
	};

	/** Starting points, from the lightest to the most patient. They are advice, not measured limits. */
	const profiles: Profile[] = [
		{
			id: 'light',
			parallel: 2,
			limits: {
				between_tracks: { min_ms: 2000, max_ms: 6000 },
				between_albums: { min_ms: 20_000, max_ms: 60_000 },
				break_after_tracks: 40,
				break_after_albums: 4,
				break_after_megabytes: 1500,
				break_length: { min_ms: 300_000, max_ms: 600_000 },
				tracks_per_hour: 60,
				ultra_patient: false,
				cooldown_ms: 300_000
			}
		},
		{
			id: 'careful',
			parallel: 2,
			limits: {
				between_tracks: { min_ms: 3000, max_ms: 7000 },
				between_albums: { min_ms: 30_000, max_ms: 75_000 },
				break_after_tracks: 32,
				break_after_albums: 3,
				break_after_megabytes: 1250,
				break_length: { min_ms: 420_000, max_ms: 720_000 },
				tracks_per_hour: 50,
				ultra_patient: false,
				cooldown_ms: 300_000
			}
		},
		{
			id: 'patient',
			parallel: 1,
			limits: {
				between_tracks: { min_ms: 4000, max_ms: 8000 },
				between_albums: { min_ms: 40_000, max_ms: 90_000 },
				break_after_tracks: 25,
				break_after_albums: 2,
				break_after_megabytes: 1000,
				break_length: { min_ms: 600_000, max_ms: 900_000 },
				tracks_per_hour: 40,
				ultra_patient: false,
				cooldown_ms: 300_000
			}
		},
		{
			id: 'ultra',
			parallel: 1,
			limits: {
				between_tracks: { min_ms: 4000, max_ms: 8000 },
				between_albums: { min_ms: 40_000, max_ms: 90_000 },
				break_after_tracks: 0,
				break_after_albums: 0,
				break_after_megabytes: 0,
				break_length: { min_ms: 0, max_ms: 0 },
				tracks_per_hour: 60,
				ultra_patient: true,
				cooldown_ms: 300_000
			}
		}
	];

	/** What each break condition starts with when it is switched on: the "light" values, which are the defaults. */
	const suggested = profiles[0].limits;

	const sameDelay = (a: RateLimit['break_length'], b: RateLimit['break_length']) =>
		a.min_ms === b.min_ms && a.max_ms === b.max_ms;

	function matches(profile: Profile): boolean {
		const mine = draft.rate_limit;
		const theirs = profile.limits;
		return (
			draft.advanced.parallel_tracks === profile.parallel &&
			sameDelay(mine.between_tracks, theirs.between_tracks) &&
			sameDelay(mine.between_albums, theirs.between_albums) &&
			sameDelay(mine.break_length, theirs.break_length) &&
			mine.break_after_tracks === theirs.break_after_tracks &&
			mine.break_after_albums === theirs.break_after_albums &&
			mine.break_after_megabytes === theirs.break_after_megabytes &&
			mine.tracks_per_hour === theirs.tracks_per_hour &&
			Boolean(mine.ultra_patient) === theirs.ultra_patient &&
			mine.cooldown_ms === theirs.cooldown_ms
		);
	}

	const custom = $derived(!profiles.some(matches));

	function apply(profile: Profile) {
		// The limits on speed, volume and hours are kept: a starting point does not decide them
		draft.rate_limit = {
			...structuredClone(profile.limits),
			max_speed_mb: draft.rate_limit.max_speed_mb,
			daily_limit_gb: draft.rate_limit.daily_limit_gb,
			quiet_hours: draft.rate_limit.quiet_hours
		};
		draft.advanced.parallel_tracks = profile.parallel;
	}

	const cooldown = {
		get value() {
			return String(Math.round(draft.rate_limit.cooldown_ms / 1000));
		},
		set value(text: string) {
			const parsed = Number.parseInt(text, 10);
			// A second at least: without a wait, a refused item would be asked for again at once
			draft.rate_limit.cooldown_ms = Number.isFinite(parsed)
				? Math.min(3600, Math.max(1, parsed)) * 1000
				: 1000;
		}
	};

	const speed = {
		get value() {
			return String(draft.rate_limit.max_speed_mb);
		},
		set value(text: string) {
			const parsed = Number.parseInt(text, 10);
			// 0 is no limit
			draft.rate_limit.max_speed_mb = Number.isFinite(parsed) ? Math.min(10_000, Math.max(0, parsed)) : 0;
		}
	};

	const hourly = {
		get value() {
			return String(draft.rate_limit.tracks_per_hour ?? 60);
		},
		set value(text: string) {
			draft.rate_limit.tracks_per_hour = Math.min(1000, Math.max(0, Number.parseInt(text, 10) || 0));
		}
	};

	const daily = {
		get value() {
			return String(draft.rate_limit.daily_limit_gb);
		},
		set value(text: string) {
			const parsed = Number.parseInt(text, 10);
			// 0 is no limit
			draft.rate_limit.daily_limit_gb = Number.isFinite(parsed)
				? Math.min(100_000, Math.max(0, parsed))
				: 0;
		}
	};

	/** What the browser says its time is: the hours are those of the person who sets them. */
	function setBrowserZone(hours: RateLimit['quiet_hours']) {
		hours.utc_offset_minutes = -new Date().getTimezoneOffset();
		hours.timezone = Intl.DateTimeFormat().resolvedOptions().timeZone;
	}

	const clock = (minutes: number) =>
		`${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`;

	function parseClock(text: string, fallback: number): number {
		const found = /^(\d{1,2}):(\d{2})$/.exec(text);
		if (!found) return fallback;
		const [hours, minutes] = [Number(found[1]), Number(found[2])];
		return hours < 24 && minutes < 60 ? hours * 60 + minutes : fallback;
	}

	const quietOn = {
		get value() {
			return draft.rate_limit.quiet_hours.enabled;
		},
		set value(on: boolean) {
			draft.rate_limit.quiet_hours.enabled = on;
			setBrowserZone(draft.rate_limit.quiet_hours);
		}
	};

	const quietFrom = {
		get value() {
			return clock(draft.rate_limit.quiet_hours.from_minute);
		},
		set value(text: string) {
			const hours = draft.rate_limit.quiet_hours;
			hours.from_minute = parseClock(text, hours.from_minute);
			setBrowserZone(hours);
		}
	};

	const quietTo = {
		get value() {
			return clock(draft.rate_limit.quiet_hours.to_minute);
		},
		set value(text: string) {
			const hours = draft.rate_limit.quiet_hours;
			hours.to_minute = parseClock(text, hours.to_minute);
			setBrowserZone(hours);
		}
	};

	/** `+1`, `-5`, `+5:30`. */
	function utcLabel(offset: number): string {
		const sign = offset < 0 ? '-' : '+';
		const hours = Math.floor(Math.abs(offset) / 60);
		const minutes = Math.abs(offset) % 60;
		return `${sign}${hours}${minutes ? ':' + String(minutes).padStart(2, '0') : ''}`;
	}

	const gigabytes = (megabytes: number) => Math.round((megabytes / 1000) * 10) / 10;
	const minutes = (milliseconds: number) => Math.round((milliseconds / 60_000) * 10) / 10;

	const conditions = $derived.by(() => {
		const limits = draft.rate_limit;
		const named: string[] = [];
		if (limits.break_after_albums > 0)
			named.push(t('settings.rate.sum.albums', { count: limits.break_after_albums }));
		if (limits.break_after_tracks > 0)
			named.push(t('settings.rate.sum.tracks', { count: limits.break_after_tracks }));
		if (limits.break_after_megabytes > 0)
			named.push(
				limits.break_after_megabytes >= 1000
					? t('settings.rate.sum.gigabytes', { size: gigabytes(limits.break_after_megabytes) })
					: t('settings.rate.sum.megabytes', { size: limits.break_after_megabytes })
			);
		return named;
	});
</script>

<Section id="rate-limit" title={t('settings.rate')} lead={t('settings.rate.lead')}>
	<div class="group">
		<h3>{t('settings.rate.profiles')}</h3>
		<div class="profiles" role="group" aria-label={t('settings.rate.profiles')}>
			{#each profiles as profile (profile.id)}
				<button
					type="button"
					class="profile"
					aria-pressed={matches(profile)}
					onclick={() => apply(profile)}
				>
					<span class="name">{t(`settings.rate.profile.${profile.id}`)}</span>
					<span class="scope">{t(`settings.rate.profile.${profile.id}.scope`)}</span>
					<span class="figures meta">
						{profile.id === 'ultra' ? t('settings.rate.profile.ultra.figures') : t('settings.rate.profile.figures', {
							albums: profile.limits.break_after_albums,
							from: minutes(profile.limits.break_length.min_ms),
							to: minutes(profile.limits.break_length.max_ms)
						})}
					</span>
				</button>
			{/each}
			<!-- Shown as chosen as soon as a setting leaves every starting point: there is nothing to apply -->
			<button type="button" class="profile" aria-pressed={custom}>
				<span class="name">{t('settings.rate.custom')}</span>
				<span class="scope">{t('settings.rate.custom.scope')}</span>
			</button>
		</div>
		<p class="muted hint">{t('settings.rate.profiles.hint')}</p>
	</div>

	<div class="group">
		<h3>{t('settings.rate.waits')}</h3>
		<DelayField
			label={t('settings.rate.tracks')}
			hint={t('settings.rate.tracks.hint')}
			bind:value={draft.rate_limit.between_tracks}
		/>
		<DelayField
			label={t('settings.rate.albums')}
			hint={t('settings.rate.albums.hint')}
			bind:value={draft.rate_limit.between_albums}
		/>
	</div>

	<div class="group">
		<h3>{t('settings.rate.break')}</h3>
		<p class="muted hint">{t('settings.rate.break.lead')}</p>
		<BreakCondition
			label={t('settings.rate.break.tracks')}
			hint={t('settings.rate.break.tracks.hint')}
			unit={t('settings.rate.unit.tracks')}
			suggested={suggested.break_after_tracks}
			max={100_000}
			bind:value={draft.rate_limit.break_after_tracks}
		/>
		<BreakCondition
			label={t('settings.rate.break.albums')}
			hint={t('settings.rate.break.albums.hint')}
			unit={t('settings.rate.unit.albums')}
			suggested={suggested.break_after_albums}
			max={10_000}
			bind:value={draft.rate_limit.break_after_albums}
		/>
		<BreakCondition
			label={t('settings.rate.break.megabytes')}
			hint={t('settings.rate.break.megabytes.hint')}
			unit={t('settings.rate.unit.megabytes')}
			suggested={suggested.break_after_megabytes}
			max={10_000_000}
			bind:value={draft.rate_limit.break_after_megabytes}
		/>
		<DelayField
			label={t('settings.rate.breakLength')}
			hint={t('settings.rate.breakLength.hint')}
			unit="minutes"
			bind:value={draft.rate_limit.break_length}
		/>
		<p class="summary" role="status">
			{#if conditions.length === 0}
				{t('settings.rate.sum.none')}
			{:else}
				{t('settings.rate.sum.some', {
					from: minutes(draft.rate_limit.break_length.min_ms),
					to: minutes(draft.rate_limit.break_length.max_ms),
					conditions: conditions.join(t('settings.rate.sum.or'))
				})}
			{/if}
		</p>
	</div>

	<div class="group">
		<h3>{t('settings.rate.limits')}</h3>
		<Switch
			label={t('settings.rate.profile.ultra')}
			hint={t('settings.rate.profile.ultra.figures')}
			bind:checked={draft.rate_limit.ultra_patient}
		/>
		<TextField
			label={t('settings.rate.hourly.label')}
			hint={t('settings.rate.hourly.hint')}
			type="number"
			inputmode="numeric"
			min="0"
			max="1000"
			step="1"
			bind:value={hourly.value}
		/>
		<TextField
			label={t('settings.rate.speed.label')}
			hint={t('settings.rate.speed.hint')}
			type="number"
			inputmode="numeric"
			min="0"
			max="10000"
			step="1"
			bind:value={speed.value}
		/>
		<TextField
			label={t('settings.rate.daily.label')}
			hint={t('settings.rate.daily.hint')}
			type="number"
			inputmode="numeric"
			min="0"
			max="100000"
			step="1"
			bind:value={daily.value}
		/>
		{#if usage && !usageUnavailable}
			<p class="muted hint figures">
				{usage.limit_bytes > 0
					? t('settings.rate.daily.usage', { used: usageGigabytes(usage.used_bytes), limit: usageGigabytes(usage.limit_bytes) })
					: t('settings.rate.daily.usageUnlimited', { used: usageGigabytes(usage.used_bytes) })}
				{#if usage.next_reset_at !== null}
					{t('settings.rate.daily.reset', { time: formatJournalDate(usage.next_reset_at) })}
				{/if}
			</p>
		{:else if usageUnavailable}
			<p class="muted hint">{t('settings.rate.daily.usageError')}</p>
		{/if}
	</div>

	<div class="group">
		<h3>{t('settings.rate.quiet')}</h3>
		<Switch
			label={t('settings.rate.quiet.switch')}
			hint={t('settings.rate.quiet.hint')}
			bind:checked={quietOn.value}
		/>
		{#if draft.rate_limit.quiet_hours.enabled}
			<div class="hours">
				<TextField label={t('settings.rate.quiet.from')} type="time" bind:value={quietFrom.value} />
				<TextField label={t('settings.rate.quiet.to')} type="time" bind:value={quietTo.value} />
			</div>
			<p class="muted hint">
				{t('settings.rate.quiet.zone', {
					offset: draft.rate_limit.quiet_hours.timezone ?? `UTC${utcLabel(draft.rate_limit.quiet_hours.utc_offset_minutes)}`
				})}
			</p>
		{/if}
	</div>

	<div class="group">
		<h3>{t('settings.rate.refused')}</h3>
		<TextField
			label={t('settings.rate.cooldown')}
			hint={t('settings.rate.cooldown.hint')}
			type="number"
			inputmode="numeric"
			min="1"
			max="3600"
			step="1"
			bind:value={cooldown.value}
		/>
		<p class="muted hint">{t('settings.rate.parallel')}</p>
	</div>
</Section>

<style>
	.group {
		display: grid;
		gap: var(--space-3);
	}

	.group + .group {
		padding-top: var(--space-5);
		border-top: 1px solid var(--line-soft);
	}

	h3 {
		font-family: var(--font-ui);
		font-size: var(--text-md);
		font-weight: 650;
		color: var(--text);
	}

	.profiles {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr));
		gap: var(--space-3);
	}

	.profile {
		display: grid;
		align-content: start;
		gap: var(--space-1);
		padding: var(--space-3) var(--space-4);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
		background: var(--surface);
		color: var(--text);
		text-align: left;
		cursor: pointer;
		transition:
			border-color var(--duration-fast) var(--ease-out),
			background-color var(--duration-fast) var(--ease-out);
	}

	.profile:hover {
		border-color: var(--text-faint);
	}

	.profile[aria-pressed='true'] {
		border-color: var(--accent);
		background: var(--accent-wash);
	}

	.name {
		font-weight: 600;
	}

	.scope {
		font-size: var(--text-sm);
		color: var(--text-muted);
	}

	.profile .meta {
		margin-top: var(--space-1);
	}

	.hours {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(8rem, 1fr));
		gap: var(--space-3);
	}

	.hint {
		font-size: var(--text-sm);
		text-wrap: pretty;
	}

	.summary {
		padding: var(--space-3) var(--space-4);
		border-radius: var(--radius-md);
		background: var(--raised);
		font-size: var(--text-sm);
		text-wrap: pretty;
	}
</style>
