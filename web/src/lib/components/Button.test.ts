import { render } from 'svelte/server';
import { describe, expect, it } from 'vitest';
import Button from './Button.svelte';

describe('button links', () => {
	it('navigates to a page without downloading it', () => {
		const { body } = render(Button, { props: { href: '/', label: 'Sign in' } });
		expect(body).toContain('href="/"');
		expect(body).not.toMatch(/\sdownload(?:[\s=>])/);
	});

	it('allows a file link to request a download explicitly', () => {
		const { body } = render(Button, {
			props: { href: '/api/log/export', label: 'Export', download: true }
		});
		expect(body).toContain('href="/api/log/export"');
		expect(body).toMatch(/\sdownload(?:[\s=>])/);
	});
});
