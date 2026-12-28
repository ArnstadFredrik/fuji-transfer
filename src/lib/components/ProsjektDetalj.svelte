<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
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

<main>
	<div class="topp">
		<button class="small" onclick={() => (app.detalj = null)}>← Prosjekter</button>
		<h2>{app.detalj?.year}/{app.detalj?.name}</h2>
		{#if kanVise}
			<button class="small" onclick={hentBilder} disabled={laster}>
				{laster ? 'Laster …' : `Oppdater (${bilder.length})`}
			</button>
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
		<p class="error">Kunne ikke hente bilder: {feiltekst}</p>
	{:else if bilder.length === 0 && !laster}
		<p class="tom">Ingen bilder indeksert på serveren ennå.</p>
	{:else}
		<div class="verktoy">
			<label class="raa">
				<input type="checkbox" bind:checked={visRaa} />
				Vis råfiler (RAF)
			</label>
			<span class="hint">Stjerner = vurdering · ⛔ = avvis · 🚩 = plukket</span>
		</div>
		<div class="galleri">
			{#each bilder.filter((b) => visRaa || !b.raw) as b (b.subfolder + '/' + b.file)}
				{@const src = previewSrc(b)}
				<figure>
					{#if src}
						<img src={src} alt={b.file} loading="lazy" />
					{:else}
						<div class="ingen-preview">{b.file}</div>
					{/if}
					<figcaption>
						<span class="filnavn" class:raafil={b.raw}>{b.file}</span>
						<span class="stjerner">
							{#each [1, 2, 3, 4, 5] as n (n)}
								<button
									class="stjerne"
									class:lyst={b.rating >= n}
									onclick={() => settMeta(b, b.rating === n ? 0 : n, b.flag)}
									title={`${n} stjerner`}
								>
									★
								</button>
							{/each}
							<button
								class="mini"
								class:aktiv={b.rating === -1}
								onclick={() => settMeta(b, b.rating === -1 ? 0 : -1, b.flag)}
								title="Avvis"
							>
								⛔
							</button>
							<button
								class="mini"
								class:aktiv={b.flag && b.rating !== -1}
								onclick={() => settMeta(b, b.rating, !b.flag)}
								title="Plukket"
							>
								🚩
							</button>
						</span>
					</figcaption>
				</figure>
			{/each}
		</div>
	{/if}
</main>

<style>
	main {
		display: flex;
		flex-direction: column;
		gap: 12px;
	}
	.topp {
		display: flex;
		align-items: center;
		gap: 12px;
	}
	.topp h2 {
		flex: 1;
		margin: 0;
		font-size: 1rem;
	}
	.verktoy {
		display: flex;
		align-items: center;
		gap: 16px;
	}
	.raa {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.85rem;
	}
	.galleri {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
		gap: 12px;
	}
	figure {
		margin: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	img,
	.ingen-preview {
		width: 100%;
		aspect-ratio: 3 / 2;
		object-fit: cover;
		border-radius: 8px;
		background: var(--card, rgba(128, 128, 128, 0.12));
	}
	.ingen-preview {
		display: grid;
		place-items: center;
		font-size: 0.7rem;
		color: var(--muted, #888);
		padding: 8px;
		text-align: center;
		word-break: break-all;
	}
	figcaption {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.filnavn {
		font-size: 0.7rem;
		color: var(--muted, #888);
		font-family: ui-monospace, monospace;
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
		gap: 2px;
	}
	button {
		border: none;
		background: none;
		cursor: pointer;
		padding: 0 2px;
		font-size: 0.9rem;
	}
	.stjerne {
		color: rgba(128, 128, 128, 0.4);
	}
	.stjerne.lyst {
		color: #ff9f0a;
	}
	.mini {
		font-size: 0.8rem;
		opacity: 0.45;
	}
	.mini.aktiv {
		opacity: 1;
	}
	.tom,
	.error {
		color: var(--muted, #888);
		font-size: 0.9rem;
	}
	.error {
		color: #ff453a;
	}
	.hint {
		color: var(--muted, #888);
		font-size: 0.8rem;
	}
</style>
