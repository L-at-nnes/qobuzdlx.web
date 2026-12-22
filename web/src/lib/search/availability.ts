import type { TrackItem } from '#lib/types.ts';

/** What of a list of tracks can be downloaded: Qobuz only gives a 30-second sample of the others. */
export interface Availability {
	available: number;
	total: number;
	samples: number;
}

export function availability(tracks: readonly Pick<TrackItem, 'streamable'>[]): Availability {
	const available = tracks.filter((track) => track.streamable).length;
	return { available, total: tracks.length, samples: tracks.length - available };
}
