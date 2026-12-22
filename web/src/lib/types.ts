// The shapes the server speaks. They mirror the Rust side (src/web, src/download, src/settings).

export type Language = 'en' | 'fr';

export interface Account {
	id: number;
	display_name: string | null;
	email: string | null;
	plan: string | null;
}

export interface AccessStatus {
	protected: boolean;
	unlocked: boolean;
	managed: boolean;
	locked_out_seconds: number;
}

// ─── Statistics ───

/** Why the queue held back: how many times, and for how long in all. */
export interface Hold {
	count: number;
	seconds: number;
}

/** A period, boiled down. */
export interface StatsSummary {
	bytes: number;
	tracks: number;
	albums: number;
	skipped: number;
	failed: number;
	/** How long something was being received. */
	active_seconds: number;
	/** Bytes a second over the time something was being received. */
	average_bps: number;
	peak_bps: number;
	holds: Record<string, Hold>;
}

/** An hour or a day of a chart. */
export interface StatsBar {
	/** Where it starts, in Unix seconds. */
	at: number;
	bytes: number;
	tracks: number;
	albums: number;
}

export interface StatsReport {
	/** When the first thing was counted, in Unix seconds. */
	since: number | null;
	/** Each of the last four calendar days; today's is what has happened so far. */
	today: StatsSummary;
	yesterday: StatsSummary;
	two_days_ago: StatsSummary;
	three_days_ago: StatsSummary;
	/** The last 7, 15 and 30 calendar days, today included. */
	last_7_days: StatsSummary;
	last_15_days: StatsSummary;
	last_30_days: StatsSummary;
	all: StatsSummary;
	/** The 24 hours of today, yesterday, the day before and the one before that, from midnight on. */
	hours: StatsBar[][];
	/** The last 30 calendar days, today last. */
	daily: StatsBar[];
	/** By the quality that was served, over the whole history. */
	qualities: Record<string, { tracks: number; bytes: number }>;
	live: {
		running: boolean;
		bytes_per_second: number;
		wait: Progress['wait'];
	};
	limits: {
		/** 0 when there is none. */
		daily_limit_bytes: number;
		used_bytes: number;
		next_reset_at: number | null;
		/** 0 when there is none. */
		tracks_per_hour: number;
		tracks_last_hour: number;
		tracks_last_day: number;
		ultra_patient: boolean;
	};
}

/** The version that runs, and the release that replaces it when there is a newer one. */
export interface VersionInfo {
	version: string;
	/** Whether the settings let the server ask GitHub about newer versions. */
	update_check: boolean;
	latest: string | null;
	release_url: string | null;
}

export interface SessionInfo {
	signed_in: boolean;
	account: Account | null;
	/** A saved session waits for Qobuz to answer: it opens by itself when Qobuz does. */
	restoring: boolean;
	/** The password is kept: the session renews itself when Qobuz ends it. */
	renews_itself: boolean;
}

// ─── Catalogue ───

export interface AlbumItem {
	id: string;
	url: string;
	title: string;
	version: string | null;
	artist: string;
	release_date: string | null;
	tracks_count: number;
	bit_depth: number;
	sampling_rate: number;
	label: string;
	thumbnail: string;
	parental_warning: boolean;
}

export interface TrackItem {
	id: number;
	url: string;
	title: string;
	version: string | null;
	number: number;
	disc: number;
	artist: string;
	album: { id: string; title: string; thumbnail: string; release_date: string | null } | null;
	duration: number;
	bit_depth: number;
	sampling_rate: number;
	parental_warning: boolean;
	/** False when Qobuz only offers a 30-second sample of the track. */
	streamable: boolean;
}

export interface ArtistItem {
	id: number;
	url: string;
	name: string;
	picture: string | null;
	albums_count: number;
}

export interface PlaylistItem {
	id: number;
	url: string;
	name: string;
	owner: string | null;
	tracks_count: number;
	image: string | null;
}

export interface Results<T> {
	total: number;
	offset: number;
	items: T[];
}

export type SearchKind = 'albums' | 'tracks' | 'artists' | 'playlists';

// ─── Downloads ───

export type ItemStatus = 'pending' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface DailyUsage {
	used_bytes: number;
	limit_bytes: number;
	next_reset_at: number | null;
}

export interface FailedTrack {
	track_id: number;
	title: string;
	error: string;
}

export interface QueueItem {
	id: string;
	url: string;
	kind: string;
	ref_id: string;
	label: string;
	sub_label: string | null;
	thumbnail: string | null;
	status: ItemStatus;
	error: string | null;
	enqueued_at: number;
	started_at: number | null;
	finished_at: number | null;
	downloaded: number;
	skipped: number;
	already_there?: number;
	unavailable?: number;
	/** What the files written weigh. */
	bytes: number;
	failures: FailedTrack[];
	/** How many albums of the item could not be had and may be later: a retry takes only those. */
	left_out: number;
}

/** How many items the queue holds, by what they are doing. */
export interface Counts {
	pending: number;
	running: number;
	finished: number;
	/** Among the finished ones, those with something left to try again. */
	failed: number;
}

/** What a finished album cost, for guessing what the next ones will. */
export interface Sample {
	downloaded: number;
	skipped: number;
	/** From its start to its end, when both are known. */
	seconds: number | null;
	bytes: number;
}

/** What waits, counted by how well its size is known. */
export interface Work {
	albums: number;
	tracks: number;
	uncounted: number;
}

/** The part of the queue that was asked for, and what the whole of it comes to. */
export interface QueueView {
	queue: QueueItem[];
	remaining: number;
	hidden_pending: number;
	hidden_finished: number;
	counts: Counts;
	history: Sample[];
	work: Work;
}

export interface AlbumCard {
	title: string;
	artist: string;
	release_date: string | null;
	tracks_count: number;
	genre: string;
	label: string;
	quality: string;
	cover: string;
}

export interface TrackProgress {
	title: string;
	index: number;
	total: number;
	percent: number;
	bytes_per_second: number;
}

export interface Progress {
	running: boolean;
	item_id: string | null;
	percent: number;
	album: AlbumCard | null;
	/** The tracks being downloaded, by position: an album downloads several at once. */
	tracks: TrackProgress[];
	/** Why the queue stopped by itself, when it did. */
	halt: 'storage_full' | 'signed_out' | 'paused' | 'subscription_lapsed' | 'blocked' | 'app_signature_rejected' | null;
	/** The queue holds back on purpose, until the given Unix time in seconds. */
	wait: {
		reason: 'between_albums' | 'break' | 'rate_limited' | 'unreachable' | 'daily_limit' | 'hourly_limit' | 'ultra_patient' | 'quiet_hours';
		until: number;
		/** For a long break, the limit that started it. */
		condition?: 'tracks' | 'albums' | 'volume';
	} | null;
}

export type VpnPhase = 'off' | 'connecting' | 'connected' | 'failed';
export type VpnFailure = 'unreachable' | 'stopped';
export type VpnVerdict = 'reachable' | 'blocked' | 'unreachable';

/** Where this machine appears to be on the Internet, through the VPN. */
export interface VpnExit {
	ip: string;
	country: string | null;
	region: string | null;
	city: string | null;
	network: string | null;
}

export interface VpnStatus {
	/** A gluetun answers at the address given: without one the VPN cannot be used. */
	available: boolean;
	/** The VPN is switched on for the requests. */
	enabled: boolean;
	phase: VpnPhase;
	failure: VpnFailure | null;
	/** The server gluetun is connected to, by its host name. */
	server: string | null;
	/** Where the requests come from, while the VPN is on. */
	exit: VpnExit | null;
	/** What Qobuz answered the last time it was asked through the VPN. */
	qobuz: { verdict: VpnVerdict; age_seconds: number } | null;
	/** The server changed by itself until Qobuz accepts its address. */
	auto: {
		/** The user wants it (on until they switch it off). */
		enabled: boolean;
		/** It is looking for an address Qobuz accepts. */
		searching: boolean;
		attempts: number;
		max: number;
		/** It changed the server `max` times and Qobuz still refuses: it stopped. */
		gave_up: boolean;
	};
}

export interface Enqueued {
	added: number;
	requeued: number;
	duplicates: number;
	invalid: number;
}

export type LogLevel = 'errors' | 'normal' | 'detailed';

/** One line of the log: an event and its fields, which the interface words in its language. */
export interface LogLine {
	seq: number;
	at?: number;
	level: LogLevel;
	event: string;
	[field: string]: unknown;
}

// ─── Settings ───

export type Quality = 'mp3' | 'flac16' | 'flac24' | 'flac24_max';
export type Duplicates = 'skip' | 'rename' | 'overwrite';
export type ArtworkSize = number | 'original';

export interface TitleMarker {
	enabled: boolean;
	text: string;
	position: 'prefix' | 'suffix';
}

/** A wait drawn at random between two bounds, in milliseconds. */
export interface Delay {
	min_ms: number;
	max_ms: number;
}

export interface RateLimit {
	between_tracks: Delay;
	between_albums: Delay;
	break_after_tracks: number;
	break_after_albums: number;
	/** Megabytes, a megabyte being a million bytes. */
	break_after_megabytes: number;
	break_length: Delay;
	cooldown_ms: number;
	/** Megabytes per second, all the tracks together, a megabyte being a million bytes. 0: no limit. */
	max_speed_mb: number;
	/** Gigabytes (a billion bytes) written in any 24 hours at most. 0: no limit. */
	daily_limit_gb: number;
	tracks_per_hour: number;
	ultra_patient: boolean;
	/** Hours of the day when nothing is downloaded. */
	quiet_hours: QuietHours;
}

export interface QuietHours {
	enabled: boolean;
	/** Minutes since midnight, in the time zone given by `utc_offset_minutes`. */
	from_minute: number;
	to_minute: number;
	/** Local time minus UTC, in minutes. */
	utc_offset_minutes: number;
	timezone?: string | null;
}

export interface Settings {
	language: Language | null;
	download: { directory: string; quality: Quality; incomplete_directory: string };
	naming: {
		artist: string;
		album: string;
		track: string;
		compilation_track: string;
		playlist: string;
		disc: string;
		merge_artists: boolean;
		merge_artists_in_folders: boolean;
	};
	tags: {
		album: boolean;
		album_artist: boolean;
		artist: boolean;
		title: boolean;
		track_number: boolean;
		total_tracks: boolean;
		disc_number: boolean;
		total_discs: boolean;
		genre: boolean;
		year: boolean;
		release_date: boolean;
		composer: boolean;
		copyright: boolean;
		label: boolean;
		isrc: boolean;
		upc: boolean;
		release_type: boolean;
		explicit: boolean;
		cover: boolean;
		url: boolean;
		comment: boolean;
		comment_text: string;
		explicit_marker: TitleMarker;
		clean_marker: TitleMarker;
		hide_original_mix: boolean;
	};
	artwork: { embedded_size: ArtworkSize; saved_size: ArtworkSize; save_to_disk: boolean };
	advanced: {
		streamable_check: boolean;
		verify_integrity: boolean;
		fix_md5: boolean;
		download_goodies: boolean;
		playlist_positions: boolean;
		playlist_file: boolean;
		update_check: boolean;
		parallel_tracks: number;
		log_detail: LogLevel;
		duplicates: Duplicates;
	};
	rate_limit: RateLimit;
}

export type TemplateField =
	| 'artist'
	| 'album'
	| 'track'
	| 'compilation_track'
	| 'playlist'
	| 'disc';

export interface TemplateIssue {
	field: TemplateField;
	kind: 'empty' | 'rooted' | 'parent' | 'illegal_characters' | 'unknown_variable';
	detail: string | null;
}

export interface TemplatePreview {
	preview: { album: string; compilation: string; playlist: string };
	issues: TemplateIssue[];
}

export interface Verdict {
	check: 'download_folder' | 'config_folder' | 'session' | 'credentials';
	status: 'ok' | 'error';
	code: string;
	detail: string | null;
}
