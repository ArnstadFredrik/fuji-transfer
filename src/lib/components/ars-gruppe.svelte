<script lang="ts">
	import { ChevronDownIcon } from '@lucide/svelte';
	import type { Snippet } from 'svelte';

	let {
		aar,
		antall,
		tvungenApen = false,
		defaultApen = false,
		children
	}: {
		aar: number;
		antall: number;
		/** Søk aktivt: folden tvinges åpen slik treffene er synlige. */
		tvungenApen?: boolean;
		/** Nyeste år åpnes som standard. */
		defaultApen?: boolean;
		children: Snippet;
	} = $props();

	let apen = $state(false);

	// Fold-tilstanden gjenopprettes ved retur til prosjektoversikten
	// (sessionStorage pr år); mangler lagret verdi brukes defaultApen og
	// den lagres, så ALLE folds har state ved retur.
	const foldNokkel = $derived(`prosjekter-fold-${aar}`);
	$effect(() => {
		const lagret = sessionStorage.getItem(foldNokkel);
		if (lagret !== null) {
			apen = lagret === '1';
		} else {
			apen = defaultApen;
			sessionStorage.setItem(foldNokkel, apen ? '1' : '0');
		}
	});

	// Søk tvinger folden åpen; når søket fjernes beholder brukeren valget.
	$effect(() => {
		if (tvungenApen) apen = true;
	});

	function toggle() {
		apen = !apen;
		sessionStorage.setItem(foldNokkel, apen ? '1' : '0');
	}

	const panelId = $derived(`ars-panel-${aar}`);
</script>

<section class="ars">
	<button
		type="button"
		class="tigger"
		aria-expanded={apen}
		aria-controls={panelId}
		onclick={toggle}
	>
		<span class="aar">{aar}</span>
		<span class="antall">{antall} {antall === 1 ? 'prosjekt' : 'prosjekter'}</span>
		<ChevronDownIcon class="chevron" aria-hidden="true" />
	</button>

	<!-- Høyde-animering med grid-rows-trikset: 0fr → 1fr -->
	<div class="panel {apen ? 'apen' : ''}" id={panelId}>
		<div class="innhold">
			<div class="liste">
				{@render children()}
			</div>
		</div>
	</div>
</section>

<style>
	.ars {
		border-block-end: 1px solid var(--ui-border);
		padding-block-end: 0.25rem;
	}

	.tigger {
		display: flex;
		gap: 0.75rem;
		align-items: center;
		width: 100%;
		padding: 0.5rem 0.25rem;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-weight: 600;
		cursor: pointer;
		text-align: left;
	}

	.tigger:hover {
		background: var(--ui-muted);
		border-radius: var(--ui-radius);
	}

	.tigger :global(svg.chevron) {
		width: 1rem;
		height: 1rem;
		margin-inline-start: auto;
		transition: transform 0.2s ease;
	}

	.tigger[aria-expanded='true'] :global(svg.chevron) {
		transform: rotate(180deg);
	}

	.antall {
		font-weight: 400;
		font-size: 0.85rem;
		opacity: 0.7;
	}

	.panel {
		display: grid;
		grid-template-rows: 0fr;
		transition: grid-template-rows 0.25s ease;
	}

	.panel.apen {
		grid-template-rows: 1fr;
	}

	.innhold {
		overflow: hidden;
		min-height: 0;
	}

	.liste {
		display: grid;
		gap: 0.75rem;
		padding-block: 0.5rem 0.75rem;
	}
</style>
