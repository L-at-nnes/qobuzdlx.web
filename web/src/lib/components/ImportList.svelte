<script lang="ts">
	import { t } from '#lib/i18n/index.svelte.ts';
	import { importText } from '#lib/state/enqueue.ts';
	import { toast } from '#lib/state/toast.svelte.ts';
	import Button from './Button.svelte';

	/** What the server reads: the same bound as its own. */
	const MAX_BYTES = 16 * 1024 * 1024;

	let input: HTMLInputElement;
	let busy = $state(false);

	async function chosen() {
		const file = input.files?.[0];
		// The same file chosen twice has to fire again
		input.value = '';
		if (!file) return;
		if (file.size > MAX_BYTES) {
			toast.error(t('import.tooBig'));
			return;
		}

		busy = true;
		try {
			await importText(await file.text());
		} finally {
			busy = false;
		}
	}
</script>

<input
	bind:this={input}
	class="visually-hidden"
	type="file"
	accept=".txt,text/plain"
	tabindex="-1"
	aria-hidden="true"
	onchange={chosen}
/>
<Button variant="quiet" icon="upload" loading={busy} title={t('import.hint')} onclick={() => input.click()}>
	{t('import.button')}
</Button>
