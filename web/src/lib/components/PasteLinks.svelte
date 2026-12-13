<script lang="ts">
	import { t } from '#lib/i18n/index.svelte.ts';
	import { importText } from '#lib/state/enqueue.ts';
	import Button from './Button.svelte';

	let { onclose }: { onclose: () => void } = $props();

	let text = $state('');
	let busy = $state(false);
	const uid = $props.id();

	async function add() {
		if (!text.trim()) return;
		busy = true;
		try {
			if (await importText(text)) onclose();
		} finally {
			busy = false;
		}
	}
</script>

<form
	class="paste"
	onsubmit={(event) => {
		event.preventDefault();
		void add();
	}}
>
	<label for="paste-{uid}">{t('paste.label')}</label>
	<!-- svelte-ignore a11y_autofocus -->
	<textarea
		id="paste-{uid}"
		bind:value={text}
		rows="4"
		spellcheck="false"
		autofocus
		placeholder="https://play.qobuz.com/album/…"
		aria-describedby="paste-{uid}-hint"
	></textarea>
	<p class="hint" id="paste-{uid}-hint">{t('paste.hint')}</p>
	<div class="actions">
		<Button type="submit" variant="primary" icon="download" loading={busy} disabled={!text.trim()}>
			{t('paste.add')}
		</Button>
		<Button variant="ghost" onclick={onclose}>{t('common.cancel')}</Button>
	</div>
</form>

<style>
	.paste {
		display: grid;
		gap: var(--space-2);
		padding: var(--space-4);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
	}

	label {
		font-size: var(--text-sm);
		font-weight: 600;
	}

	textarea {
		width: 100%;
		min-height: 6rem;
		padding: var(--space-3);
		border: 1px solid var(--line);
		border-radius: var(--radius-md);
		background: var(--sunken);
		color: var(--text);
		resize: vertical;
		transition: border-color var(--duration-fast) var(--ease-out);
	}

	textarea::placeholder {
		color: var(--text-faint);
	}

	textarea:hover {
		border-color: var(--text-faint);
	}

	textarea:focus-visible {
		border-color: var(--accent);
	}

	.hint {
		font-size: var(--text-sm);
		color: var(--text-muted);
		text-wrap: pretty;
	}

	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
