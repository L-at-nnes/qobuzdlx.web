/** A transfer speed the way a person reads it: `1.2 MB/s`, `640 KB/s`. */
export function formatSpeed(bytesPerSecond: number, language = 'en'): string {
	if (!bytesPerSecond || bytesPerSecond < 0) return '';
	const number = (value: number, digits: number) =>
		new Intl.NumberFormat(language, {
			minimumFractionDigits: digits,
			maximumFractionDigits: digits
		}).format(value);
	const megabytes = bytesPerSecond / (1000 * 1000);
	return megabytes >= 1
		? `${number(megabytes, 1)} MB/s`
		: `${number(Math.max(1, Math.round(bytesPerSecond / 1000)), 0)} KB/s`;
}

/** How long ago something was, as `3 min` or `2 h`: enough to tell old from new in a queue. */
export function formatAge(seconds: number): string {
	const elapsed = Math.max(0, seconds);
	if (elapsed < 60) return '< 1 min';
	if (elapsed < 3600) return `${Math.floor(elapsed / 60)} min`;
	if (elapsed < 86400) return `${Math.floor(elapsed / 3600)} h`;
	return `${Math.floor(elapsed / 86400)} d`;
}

const journalDate = new Intl.DateTimeFormat('en-GB', {
	day: '2-digit',
	month: '2-digit',
	year: 'numeric',
	hour: '2-digit',
	minute: '2-digit',
	second: '2-digit',
	hourCycle: 'h23'
});

export function formatJournalDate(seconds: number): string {
	return journalDate.format(seconds * 1000);
}

/** A volume of data the way a person reads it: `48.3 GB`, `640 MB`, `12 KB`. Decimal, like the limits. */
export function formatBytes(bytes: number, language = 'en'): string {
	const number = (value: number, digits: number) =>
		new Intl.NumberFormat(language, {
			minimumFractionDigits: digits,
			maximumFractionDigits: digits
		}).format(value);
	if (!bytes || bytes < 0) return `${number(0, 0)} MB`;
	if (bytes >= 1e12) return `${number(bytes / 1e12, 2)} TB`;
	if (bytes >= 1e9) return `${number(bytes / 1e9, bytes >= 1e10 ? 1 : 2)} GB`;
	if (bytes >= 1e6) return `${number(bytes / 1e6, bytes >= 1e8 ? 0 : 1)} MB`;
	return `${number(Math.max(1, Math.round(bytes / 1e3)), 0)} KB`;
}

/** A length of time, with its two largest units: `3 h 20 min`, `45 s`, `2 d 4 h`. */
export function formatDuration(seconds: number): string {
	const total = Math.max(0, Math.round(seconds));
	if (total < 60) return `${total} s`;
	const minutes = Math.floor(total / 60);
	if (minutes < 60) return `${minutes} min`;
	const hours = Math.floor(minutes / 60);
	if (hours < 24) return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
	const days = Math.floor(hours / 24);
	return hours % 24 ? `${days} d ${hours % 24} h` : `${days} d`;
}
