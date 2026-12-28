<script lang="ts">
	import { app, fmtSize, type ProjectInfo } from '../appstate.svelte';

	function visningsnavn(p: { name: string }): string {
		// server-prosjektene mangler lokal info — finn match
		const lokal = app.projects.find((x) => x.name === p.name);
		return lokal ? lokal.name : p.name;
	}

	// Slå sammen lokale og server-prosjekter, gruppert per år, nyeste først
	type Rad = { year: number; name: string; lokal: ProjectInfo | null; onServer: boolean };
	const rader = $derived.by(() => {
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

<main>
	{#if ikkeOpplastet.prosjekter > 0}
		<div class="badge">
			⬆ {ikkeOpplastet.prosjekter} prosjekt{ikkeOpplastet.prosjekter === 1 ? '' : 'er'} ·
			{ikkeOpplastet.bilder} bilde{ikkeOpplastet.bilder === 1 ? '' : 'r'} ikke lastet opp
		</div>
	{/if}

	<ul class="tre">
		{#each rader as rad (rad.year + rad.name)}
			{@const p = rad.lokal}
			<li>
				<button
					class="rad"
					onclick={() =>
						(app.detalj = { year: rad.year, name: rad.name, onServer: rad.onServer })}
				>
					<span class="pname">
						{rad.year}/{visningsnavn(rad)}
						{#if p && !rad.onServer}
							<span class="lokalmerke">(lokal)</span>
						{/if}
					</span>
					{#if p}
						<span class="pcount">
							{p.files} filer · {fmtSize(p.bytes)}
						</span>
						{#if p.files > 0 && p.uploaded >= p.files}
							<span class="tag done">opplastet</span>
						{:else if p.uploaded > 0}
							<span class="tag">{p.uploaded}/{p.files} opplastet</span>
						{:else}
							<span class="tag">ikke lastet opp</span>
						{/if}
					{:else}
						<span class="pcount">
							{#if app.projects.some((x) => x.name === rad.name)}
								på server
							{:else}
								server-prosjekt
							{/if}
						</span>
					{/if}
					<span class="tag server-tag" class:onserver={rad.onServer}>
						{rad.onServer ? 'på server' : 'kun lokal'}</span
					>
				</button>
			</li>
		{/each}
	</ul>

	{#if rader.length === 0}
		<p class="tom">
			Ingen prosjekter ennå. Importer bilder på Import-fanen, eller oppdater
			server-treet i innstillingene.
		</p>
	{/if}
</main>

<style>
	main {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.badge {
		align-self: flex-start;
		background: rgba(255, 159, 10, 0.15);
		color: #ff9f0a;
		border: 1px solid rgba(255, 159, 10, 0.4);
		border-radius: 999px;
		padding: 4px 14px;
		font-size: 0.85rem;
		font-weight: 600;
	}
	.tre {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.rad {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 10px;
		background: var(--card, rgba(128, 128, 128, 0.08));
		border: 1px solid var(--border, rgba(128, 128, 128, 0.2));
		border-radius: 10px;
		padding: 10px 14px;
		font: inherit;
		color: inherit;
		cursor: pointer;
		text-align: left;
	}
	.rad:hover {
		border-color: #34c759;
	}
	.pname {
		flex: 1.4;
		font-weight: 500;
	}
	.lokalmerke {
		color: #ff9f0a;
		font-weight: 600;
		font-size: 0.85em;
		margin-left: 4px;
	}
	.pcount {
		color: var(--muted, #888);
		font-size: 0.8rem;
		font-variant-numeric: tabular-nums;
		flex: 1;
	}
	.tag {
		font-size: 0.75rem;
		color: var(--muted, #888);
	}
	.tag.done {
		color: #34c759;
	}
	.server-tag {
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		border-radius: 999px;
		padding: 1px 8px;
		flex: none;
	}
	.server-tag.onserver {
		color: #34c759;
		border-color: #34c759;
	}
	.tom {
		color: var(--muted, #888);
		font-size: 0.9rem;
	}
</style>
