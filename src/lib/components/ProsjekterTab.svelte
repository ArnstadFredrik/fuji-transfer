<script lang="ts">
	import { ChevronDownIcon, SearchIcon, XIcon } from '@lucide/svelte';
	import { Input } from '@ui-sdk/svelte/input';
	import { ArSGruppe, Tomt } from '@arnstadfredrik/bilde-ui';
	import { invoke, Channel } from '@tauri-apps/api/core';
	import { app, fmtSize, matcher, erOnline, forberedServerMeta, type ProjectInfo } from '../appstate.svelte';

	let sok = $state('');
	let bareLokale = $state(false);


	type Rad = { year: number; name: string; lokal: ProjectInfo | null; onServer: boolean };

	// Slå sammen lokale og server-prosjekter
	const alle = $derived.by(() => {
		const ut = new Map<string, Rad>();
		for (const p of app.projects) {
			ut.set(`${p.year}|${p.name}`, {
				year: p.year,
				name: p.name,
				lokal: p,
				onServer: p.onServer
			});
		}
		for (const sp of app.serverProjects) {
			const nokkel = `${sp.year}|${sp.name}`;
			if (!ut.has(nokkel)) {
				ut.set(nokkel, { year: sp.year, name: sp.name, lokal: null, onServer: true });
			}
		}
		return [...ut.values()].sort((a, b) => b.year - a.year || a.name.localeCompare(b.name));
	});

	const rader = $derived(
		alle.filter(
			(r) => (!bareLokale || (r.lokal && !r.onServer)) && matcher(r.name, r.year, sok)
		)
	);

	/** År-grupper i data-rekkefølge (nyeste år først). */
	const aarGrupper = $derived.by(() => {
		const map = new Map<number, Rad[]>();
		for (const rad of rader) {
			const liste = map.get(rad.year) ?? [];
			liste.push(rad);
			map.set(rad.year, liste);
		}
		return [...map.entries()].map(([aar, prosjekter]) => ({ aar, prosjekter }));
	});

	// Prosjekter som bare finnes lokalt (ikke på serveren)
	const kunLokale = $derived(alle.filter((r) => r.lokal && !r.onServer).length);

	const sokAktiv = $derived(sok.trim().length > 0);

	/** Prosjekter som allerede er forberedt — hover-forberedelse én gang. */
	const forberedt = new Set<string>();

	function forberedPreviews(rad: Rad) {
		// Prediktiv status-henting: serverens per-bilde-meta (kun status,
		// ingen bildeinnhold) cacher ved hover — prosjekt-åpningen har
		// ferske vurderinger klar uten ekstra nettverks-tur.
		if (rad.onServer && erOnline()) {
			forberedServerMeta(app.injectUrl, rad.year, rad.name).catch(() => {});
		}
		// Lokale prosjekter: generer previews NÅ, så galleriet er klart
		// når prosjektet åpnes. Ikonisk: fire-and-forget, ingen visning.
		if (!rad.lokal || forberedt.has(`${rad.year}/${rad.name}`)) return;
		forberedt.add(`${rad.year}/${rad.name}`);
		const kanal = new Channel();
		invoke('generer_previews', {
			dir: app.dir,
			year: rad.year,
			project: rad.name,
			onFerdig: kanal
		}).catch(() => {
			// stille — generering skjer ellers ved åpning
		});
	}

	// Chip-tilstand for lokale prosjekter: 'server' | 'opplastet' | 'delvis' | 'lokal'
	type ChipTilstand = 'server' | 'opplastet' | 'delvis' | 'lokal';
	function chipTilstand(rad: Rad): ChipTilstand {
		if (rad.onServer) return 'server';
		const f = rad.lokal?.files ?? 0;
		const u = rad.lokal?.uploaded ?? 0;
		if (f > 0 && u >= f) return 'opplastet';
		if (u > 0) return 'delvis';
		return 'lokal';
	}

	// Badge: prosjekter og bilder som ikke er lastet opp
	const ikkeOpplastet = $derived.by(() => {
		let prosjekter = 0;
		let bilder = 0;
		for (const p of app.projects) {
			const mangler = p.files - p.uploaded;
			if (mangler > 0) {
				prosjekter += 1;
				bilder += mangler;
			}
		}
		return { prosjekter, bilder };
	});
</script>

<div class="stack">
	{#if ikkeOpplastet.prosjekter > 0}
		<p class="badge" role="status">
			{ikkeOpplastet.prosjekter}
			prosjekt{ikkeOpplastet.prosjekter === 1 ? '' : 'er'} ·
			{ikkeOpplastet.bilder} bilde{ikkeOpplastet.bilder === 1 ? '' : 'r'} ikke lastet opp
		</p>
	{/if}

	{#if kunLokale > 0}
		<button
			type="button"
			class="lokal-filter"
			data-aktiv={bareLokale ? '' : undefined}
			onclick={() => (bareLokale = !bareLokale)}
			aria-pressed={bareLokale}
		>
			{bareLokale ? 'Viser bare lokale' : `${kunLokale} bare lokalt`}
		</button>
	{/if}
	<div class="sokelinje">
		<SearchIcon class="sok-ikon" aria-hidden="true" />
		<Input
			bind:value={sok}
			placeholder="Søk i prosjekter (navn eller år)"
			aria-label="Søk i prosjekter"
		/>
		{#if sok.length > 0}
			<button class="tomm" type="button" aria-label="Tøm søk" onclick={() => (sok = '')}>
				<XIcon aria-hidden="true" size={14} />
			</button>
		{/if}
	</div>

	{#if rader.length === 0}
		<Tomt>{sokAktiv
				? `Ingen prosjekter matcher «${sok}».`
				: 'Ingen prosjekter ennå. Importer bilder på Import-fanen.'}</Tomt>
	{:else}
		{#each aarGrupper as gruppe (gruppe.aar)}
			<ArSGruppe aar={gruppe.aar} antall={gruppe.prosjekter.length} tvungenApen={sokAktiv}>
				<ul class="tre">
					{#each gruppe.prosjekter as rad (rad.year + rad.name)}
						<li>
							<button
								class="rad"
								onclick={() =>
									(app.detalj = { year: rad.year, name: rad.name, onServer: rad.onServer })}
								onmouseenter={() => forberedPreviews(rad)}
								onfocus={() => forberedPreviews(rad)}
							>
								<span class="pname">
									{rad.name}
									{#if rad.lokal && !rad.onServer}
										<span class="chip" data-slot="chip">(lokal)</span>
									{/if}
								</span>
								{#if rad.lokal}
									<span class="pcount">{rad.lokal?.files ?? 0} filer · {fmtSize(rad.lokal?.bytes ?? 0)}</span>
									{#if (rad.lokal?.files ?? 0) > 0 && rad.lokal != null && (rad.lokal?.uploaded ?? 0) >= rad.lokal.files}
										<span class="status-merke ok">opplastet</span>
									{:else if rad.lokal && rad.lokal.uploaded > 0}
										<span class="status-merke">{rad.lokal?.uploaded ?? 0}/{rad.lokal?.files ?? 0} opplastet</span>
									{:else}
										<span class="status-merke">ikke lastet opp</span>
									{/if}
								{:else}
									<span class="pcount">server-prosjekt</span>
								{/if}
								<span
									class="chip"
									data-slot="chip"
									data-onserver={rad.onServer ? '' : undefined}
									data-opplastet={chipTilstand(rad) === 'opplastet' ? '' : undefined}
									data-delvis={chipTilstand(rad) === 'delvis' ? '' : undefined}
								>
									{#if chipTilstand(rad) === 'server'}
										på server
									{:else if chipTilstand(rad) === 'opplastet'}
										Opplastet
									{:else if chipTilstand(rad) === 'delvis'}
										{rad.lokal?.uploaded ?? 0}/{rad.lokal?.files ?? 0} opplastet
									{:else}
										kun lokal
									{/if}
								</span>
							</button>
						</li>
					{/each}
				</ul>
			</ArSGruppe>
		{/each}
	{/if}
</div>

<style>
	.badge {
		align-self: flex-start;
		margin: 0;
		padding: 0.25rem 0.9rem;
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		background: var(--ui-muted);
		color: var(--ui-foreground);
		font-size: 0.85rem;
		font-weight: 600;
	}

	.sokelinje {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.sokelinje :global(.sok-ikon) {
		width: 1rem;
		height: 1rem;
		color: var(--ui-muted-foreground);
		flex: none;
	}

	.sokelinje :global(input) {
		flex: 1;
	}

	.tomm {
		border: none;
		background: none;
		color: var(--ui-muted-foreground);
		cursor: pointer;
		padding: 0.2rem;
		border-radius: var(--ui-radius);
	}

	.tomm:hover {
		background: var(--ui-muted);
		color: var(--ui-foreground);
	}

	.tre {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}

	.rad {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.45rem 0.5rem;
		border: none;
		background: none;
		font: inherit;
		font-size: 0.9rem;
		color: inherit;
		cursor: pointer;
		text-align: left;
		border-radius: var(--ui-radius);
		transition: background 0.15s ease;
	}

	.rad:hover,
	.rad:focus-visible {
		background: var(--ui-muted);
	}

	.pname {
		flex: 1.4;
		font-weight: 500;
	}

	.pcount {
		color: var(--ui-muted-foreground);
		font-size: 0.8rem;
		font-variant-numeric: tabular-nums;
		flex: 1;
	}

	.status-merke {
		font-size: 0.75rem;
		color: var(--ui-muted-foreground);
		flex: none;
	}

	.status-merke.ok {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.chip {
		font-size: 0.72rem;
		color: var(--ui-muted-foreground);
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		padding: 0.05rem 0.5rem;
		flex: none;
		font-weight: 600;
	}

	.chip[data-onserver] {
		color: var(--ui-primary);
		border-color: var(--ui-primary);
	}

	.chip[data-opplastet] {
		color: var(--ui-success, #2e9e5b);
		border-color: var(--ui-success, #2e9e5b);
	}

	.chip[data-delvis] {
		color: var(--ui-warning, #b9860b);
		border-color: var(--ui-warning, #b9860b);
	}

	.lokal-filter {
		align-self: flex-start;
		margin: 0;
		padding: 0.25rem 0.9rem;
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		background: none;
		color: var(--ui-muted-foreground);
		font: inherit;
		font-size: 0.85rem;
		font-weight: 600;
		cursor: pointer;
	}

	.lokal-filter[data-aktiv] {
		border-color: var(--ui-primary);
		color: var(--ui-primary);
		background: var(--ui-muted);
	}


</style>
