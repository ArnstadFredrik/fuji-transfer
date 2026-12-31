<script lang="ts">
	import { page } from '$app/state';
	import { invalidateAll } from '$app/navigation';
	import { app, addLog } from '#lib/appstate.svelte';

	// Logg feilen (med stack hvis den finnes) — uhndterte feiler i
	// rendering er tidligere blitt stående som en stille hel-side-500.
	$effect(() => {
		const feil = page.error;
		const tekst =
			feil instanceof Error ? `${feil.message}\n${feil.stack ?? ''}` : String(feil ?? 'ukjent');
		addLog(`Visningsfeil: ${tekst}`);
		console.error('Visningsfeil:', feil);
	});

	function tilbake() {
		app.detalj = null;
		app.tab = 'prosjekter';
		void invalidateAll();
	}
</script>

<div class="feilside">
	<h1>{page.status}</h1>
	<p>{(page.error instanceof Error ? page.error.message : String(page.error ?? '')) || 'Noe gikk galt.'}</p>
	<p class="hint">Feilen er logget. Du kan fortsette — klikk for å gå tilbake til prosjektlisten.</p>
	<button onclick={tilbake}>Til prosjektlisten</button>
</div>

<style>
	.feilside {
		min-height: 60vh;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: 0.75rem;
		padding: 2rem;
		text-align: center;
	}
	h1 {
		font-size: 2rem;
		font-weight: 700;
	}
	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.85rem;
		max-width: 28rem;
	}
	button {
		background: var(--ui-primary, #4a9eff);
		color: #fff;
		border: none;
		border-radius: var(--ui-radius, 0.5rem);
		padding: 0.5rem 1rem;
		font-weight: 600;
		cursor: pointer;
	}
</style>
