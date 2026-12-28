<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ArrowLeftIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Checkbox } from '@ui-sdk/svelte/checkbox';
	import { Label } from '@ui-sdk/svelte/label';
	import { app, addLog, erOnline, prosjektUrl, type Bilde } from '../appstate.svelte';

	let bilder = $state<Bilde[]>([]);
	let laster = $state(false);
	let feiltekst = $state('');
	let visRaa = $state(false);

	const kanVise = $derived(app.detalj !== null && app.detalj.onServer && erOnline());

	async function hentBilder() {
		if (!app.detalj || !kanVise) return;
		laster = true;
		feiltekst = '';
		try {
			const res = await fetch(prosjektUrl(app.detalj.year, app.detalj.name, 'bilder'));
			if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
			const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
			const ut: Bilde[] = [];
			let ferdig = false;
			while (!ferdig) {
				const { value, done } = await reader.read();
				if (done) break;
				for (const linje of value.split('\n')) {
					if (!linje.trim()) continue;
					const obj = JSON.parse(linje);
					if (obj.ferdig) {
						ferdig = true;
						break;
					}
					ut.push(obj as Bilde);
				}
			}
			bilder = ut;
		} catch (e) {
			feiltekst = String(e);
		} finally {
			laster = false;
		}
	}

	function previewSrc(b: Bilde): string | null {
		if (!app.detalj || !b.preview) return null;
		return prosjektUrl(app.detalj.year, app.detalj.name, `preview/${b.preview}`);
	}

	async function settMeta(b: Bilde, rating: number, flag: boolean) {
		if (!app.detalj) return;
		const gammel = b.rating;
		const gammelFlag = b.flag;
		b.rating = rating;
		b.flag = flag;
		const url = prosjektUrl(app.detalj.year, app.detalj.name, 'meta');
		try {
			const res = await fetch(url, {
				method: 'POST',
				headers: { 'content-type': 'application/json' },
				body: JSON.stringify({
					file: b.file,
					subfolder: b.subfolder,
					rating,
					tags: b.tags,
					flag
				})
			});
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			// Samme endring i det lokale prosjektet (XMP-sidecar) — best effort
			try {
				await invoke('oppdater_lokal_meta', {
					dir: app.dir,
					year: app.detalj.year,
					project: app.detalj.name,
					subfolder: b.subfolder,
					file: b.file,
					rating,
					tags: b.tags,
					flag
				});
			} catch {
				// Lokalt bibliotek kan mangle filen (server-prosjekt) — serveren vinner
			}
		} catch (e) {
			b.rating = gammel;
			b.flag = gammelFlag;
			addLog(`Kunne ikke lagre vurdering: ${e}`);
		}
	}

	$effect(() => {
		if (app.detalj && kanVise) {
			hentBilder();
		}
	});
</script>

<div class="stack">
	<div class="topp">
		<Button class="liten" onclick={() => (app.detalj = null)}>
			<ArrowLeftIcon aria-hidden="true" size={14} />
			Prosjekter
		</Button>
		<h2>{app.detalj?.year}/{app.detalj?.name}</h2>
		{#if kanVise}
			<Button class="liten" onclick={hentBilder} disabled={laster}>
				{laster ? 'Laster …' : `Oppdater (${bilder.length})`}
			</Button>
		{/if}
	</div>

	{#if !kanVise}
		<p class="tom">
			{#if !erOnline()}
				Ingen bilde-inject-server konfigurert — vurdering og previews krever
				serveren (previews genereres der).
			{:else if app.detalj && !app.detalj.onServer}
				Dette prosjektet er kun lokalt og er ikke lastet opp til serveren
				ennå. Previews lages på serveren under import — push prosjektet for å
				få galleri og vurdering her.
			{/if}
		</p>
	{:else if feiltekst}
		<p class="feil">Kunne ikke hente bilder: {feiltekst}</p>
	{:else if bilder.length === 0 && !laster}
		<p class="tom">Ingen bilder indeksert på serveren ennå.</p>
	{:else}
		<div class="row verktoy">
			<Checkbox id="vis-raa" bind:checked={visRaa} />
			<Label for="vis-raa">Vis råfiler (RAF)</Label>
			<span class="hint">Stjerner = vurdering · ⛔ = avvis · 🚩 = plukket</span>
		</div>
		<div class="galleri">
			{#each bilder.filter((b) => visRaa || !b.raw) as b (b.subfolder + '/' + b.file)}
				<figure>
					{#if previewSrc(b)}
						<img src={previewSrc(b) ?? ''} alt={b.file} loading="lazy" />
					{:else}
						<div class="ingen-preview">{b.file}</div>
					{/if}
					<figcaption>
							<span class="filnavn {b.raw ? 'raafil' : ''}">{b.file}</span>
							<span class="stjerner">
								{#each [1, 2, 3, 4, 5] as n (n)}
									<button
										class="stjerne {b.rating >= n ? 'lyst' : ''}"
										onclick={() => settMeta(b, b.rating === n ? 0 : n, b.flag)}
										aria-label={`${b.file}: ${n} stjerner`}
									>
									★
								</button>
							{/each}
							<button
								class="mini {b.rating === -1 ? 'aktiv' : ''}"
								onclick={() => settMeta(b, b.rating === -1 ? 0 : -1, b.flag)}
								aria-label={`${b.file}: avvis`}
							>
								⛔
							</button>
							<button
								class="mini {b.flag && b.rating !== -1 ? 'aktiv' : ''}"
								onclick={() => settMeta(b, b.rating, !b.flag)}
								aria-label={`${b.file}: plukket`}
							>
								🚩
							</button>
						</span>
					</figcaption>
				</figure>
			{/each}
		</div>
	{/if}
</div>

<style>
	.topp {
		display: flex;
		align-items: center;
		gap: 0.75rem;
	}

	.topp h2 {
		flex: 1;
		margin: 0;
		font-size: 1rem;
	}

	.verktoy span.hint {
		margin-inline-start: auto;
	}

	/* Samme galleri-grid som bilde-inject, med hardt 2-kolonne-fallback. */
	.galleri {
		display: grid;
		grid-template-columns: repeat(2, 1fr);
		gap: 0.75rem;
	}

	@supports (grid-template-columns: repeat(auto-fill, minmax(min(13rem, 100%), 1fr))) {
		.galleri {
			grid-template-columns: repeat(auto-fill, minmax(min(13rem, 100%), 1fr));
		}
	}

	figure {
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
	}

	img,
	.ingen-preview {
		width: 100%;
		aspect-ratio: 3 / 2;
		object-fit: cover;
		border-radius: var(--ui-radius);
		background: var(--ui-muted);
	}

	.ingen-preview {
		display: grid;
		place-items: center;
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
		padding: 0.5rem;
		text-align: center;
		word-break: break-all;
	}

	figcaption {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}

	.filnavn {
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
		font-family: var(--ui-font-mono, ui-monospace, monospace);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.filnavn.raafil {
		opacity: 0.6;
	}

	.stjerner {
		display: flex;
		align-items: center;
		gap: 0.1rem;
	}

	button.stjerne,
	button.mini {
		border: none;
		background: none;
		cursor: pointer;
		padding: 0 0.1rem;
		font-size: 0.9rem;
		line-height: 1;
	}

	.stjerne {
		color: var(--ui-muted-foreground);
		opacity: 0.5;
	}

	.stjerne.lyst {
		color: var(--ui-rating-color);
		opacity: 1;
	}

	.mini {
		font-size: 0.8rem;
		opacity: 0.45;
	}

	.mini.aktiv {
		opacity: 1;
	}

	:global(button.liten) {
		font-size: 0.85rem;
		padding: 0.3rem 0.8rem;
	}

	.tom,
	.feil {
		color: var(--ui-muted-foreground);
		font-size: 0.9rem;
	}

	.feil {
		color: var(--ui-destructive);
	}

	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.8rem;
	}
</style>
