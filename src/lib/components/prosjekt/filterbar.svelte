<script lang="ts">
	import { BanIcon, FilterIcon, FlagIcon, FlagOffIcon, StarIcon } from '@lucide/svelte';

	// Kopiert fra bilde-inject (prosjekt/filterbar.svelte) — samme uttrykk.
	// haptikk er en liten stub (navigator.vibrate der det finnes).
	function haptikk(type: 'selection' | 'soft'): void {
		if (typeof navigator !== 'undefined' && 'vibrate' in navigator) {
			try {
				navigator.vibrate(type === 'selection' ? 10 : 5);
			} catch {
				// enheten vibrerer ikke — helt ok
			}
		}
	}

	let {
		minRating = $bindable(0),
		flagModus = $bindable<'alle' | 'flagget' | 'uflagget'>('alle'),
		visAvviste = $bindable(false),
		kunRaw = $bindable(true)
	}: {
		minRating?: number;
		flagModus?: 'alle' | 'flagget' | 'uflagget';
		visAvviste?: boolean;
		/** Bare RAW-bilder — standard på. */
		kunRaw?: boolean;
	} = $props();

	const noeAktiv = $derived(minRating > 0 || flagModus !== 'alle' || visAvviste || !kunRaw);

	function velgStjerne(n: number) {
		// Samme stjerne igjen fjerner filteret
		haptikk('selection');
		minRating = minRating === n ? 0 : n;
	}

	function velgFlag(modus: 'flagget' | 'uflagget') {
		// Flagg og uflagget er gjensidig eksklusive; samme valg igjen = alle
		haptikk('selection');
		flagModus = flagModus === modus ? 'alle' : modus;
	}

	function nullstill() {
		haptikk('soft');
		minRating = 0;
		flagModus = 'alle';
		visAvviste = false;
		kunRaw = true; // RAW-utvalget er standard
	}
</script>

<div class="filterbar" data-slot="filterbar" role="group" aria-label="Filtrer bilder">
	<button
		type="button"
		class="verktoy trakt"
		aria-label="Nullstill filtre"
		aria-pressed={noeAktiv}
		onclick={nullstill}
	>
		<FilterIcon aria-hidden="true" />
	</button>

	<div class="stjerner" role="group" aria-label="Minimum stjerner">
		{#each [1, 2, 3, 4, 5] as n (n)}
			<button
				type="button"
				class="verktoy stjerne"
				aria-pressed={minRating >= n}
				aria-label={`${n} stjerner og opp`}
				onclick={() => velgStjerne(n)}
			>
				<StarIcon aria-hidden="true" />
			</button>
		{/each}
		<span class="storre" aria-hidden="true">≥</span>
	</div>

	<span class="skille" aria-hidden="true"></span>

	<button
		type="button"
		class="verktoy"
		aria-pressed={flagModus === 'flagget'}
		aria-label="Kun flaggede"
		onclick={() => velgFlag('flagget')}
	>
		<FlagIcon aria-hidden="true" />
	</button>
	<button
		type="button"
		class="verktoy"
		aria-pressed={flagModus === 'uflagget'}
		aria-label="Kun uflaggede"
		onclick={() => velgFlag('uflagget')}
	>
		<FlagOffIcon aria-hidden="true" />
	</button>
	<button
		type="button"
		class="verktoy"
		aria-pressed={visAvviste}
		aria-label="Kun avviste"
		onclick={() => (visAvviste = !visAvviste)}
	>
		<BanIcon aria-hidden="true" />
	</button>

	<span class="skille" aria-hidden="true"></span>

	<button
		type="button"
		class="verktoy raw"
		aria-pressed={kunRaw}
		aria-label="Bare RAW-bilder"
		title="Bare RAW-bilder"
		onclick={() => {
			haptikk('selection');
			kunRaw = !kunRaw;
		}}
	>
		<span class="raw-merke" aria-hidden="true">RAW</span>
	</button>
</div>

<style>
	.filterbar {
		display: inline-flex;
		gap: 0.25rem;
		align-items: center;
		padding: 0.3rem 0.5rem;
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		background: var(--ui-background);
		flex-wrap: wrap;
	}

	.verktoy {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2rem;
		height: 2rem;
		border: none;
		border-radius: 0.375rem;
		background: none;
		color: var(--ui-muted-foreground);
		cursor: pointer;
	}

	.verktoy:hover {
		background: var(--ui-muted);
		color: var(--ui-foreground);
	}

	.verktoy[aria-pressed='true'] {
		color: var(--ui-primary);
		background: var(--ui-muted);
	}

	.verktoy :global(svg) {
		width: 1.1rem;
		height: 1.1rem;
	}

	.stjerner {
		display: inline-flex;
		gap: 0.25rem;
		align-items: center;
	}

	.stjerne[aria-pressed='true'] :global(svg) {
		fill: currentColor;
	}

	.storre {
		font-size: 0.85rem;
		opacity: 0.6;
		padding-inline: 0.15rem;
		font-variant-numeric: tabular-nums;
	}

	.skille {
		width: 1px;
		height: 1.25rem;
		background: var(--ui-border);
		margin-inline: 0.25rem;
	}

	.raw {
		width: auto;
		padding-inline: 0.4rem;
	}

	.raw-merke {
		font-size: 0.7rem;
		font-weight: 700;
		letter-spacing: 0.02em;
	}

	.raw[aria-pressed='true'] {
		color: var(--ui-primary-foreground);
		background: var(--ui-primary);
	}
</style>
