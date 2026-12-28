<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { ArrowLeftIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Checkbox } from '@ui-sdk/svelte/checkbox';
	import { Label } from '@ui-sdk/svelte/label';
	import { app, addLog, erOnline, prosjektUrl, type Bilde } from '../appstate.svelte';

	type GalleriBilde = {
		file: string;
		subfolder: string;
		raw: boolean;
		rating: number;
		flag: boolean;
		tags: string[];
		src: string | null;
		/** Server-prosjekt: meta går rett til serveren. Lokalt: sidecar + push. */
		kilde: 'server' | 'lokal';
		opplastet: boolean;
	};

	let bilder = $state<GalleriBilde[]>([]);
	let laster = $state(false);
	let feiltekst = $state('');
	let visRaa = $state(false);

	const lokalKopi = $derived(
		app.projects.find((p) => app.detalj && p.name === app.detalj.name && p.year === app.detalj.year) ??
			null
	);
	let bilderKilde = $state<'server' | 'lokal'>('lokal');
	/** Server-data har previews og db-vurdering — foretrukket kilde når tilgjengelig. */
	const brukServer = $derived(
		app.detalj !== null && app.detalj.onServer && erOnline() && bilderKilde === 'server'
	);

	const kanVise = $derived(app.detalj !== null && (lokalKopi !== null || (app.detalj.onServer && erOnline())));

	function lokalSti(b: { subfolder: string; file: string }): string | null {
		if (!app.detalj || !app.dir) return null;
		return `${app.dir}/${app.detalj.year}/${app.detalj.name}/${b.subfolder}/${b.file}`;
	}

	function previewUrl(b: { subfolder: string; file: string }): string | null {
		if (!app.detalj) return null;
		if (bilderKilde === 'server') {
			return b['preview' as keyof typeof b]
				? prosjektUrl(app.detalj.year, app.detalj.name, `preview/${(b as Bilde).preview}`)
				: null;
		}
		const sti = lokalSti(b);
		return sti ? `preview://localhost/?sti=${encodeURIComponent(sti)}` : null;
	}

	/** Server-strømmen (NDJSON) eller det lokale biblioteket. */
	async function hentBilder() {
		if (!app.detalj) return;
		laster = true;
		feiltekst = '';
		bilder = [];
		try {
			if (app.detalj.onServer && erOnline()) {
				bilderKilde = 'server';
				bilder = await hentServerBilder();
			} else {
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
			}
		} catch (e) {
			// Serveren kan være utilgjengelig — fall tilbake til lokalt bibliotek
			if (bilderKilde === 'server' && lokalKopi) {
				addLog(`Serveren svarer ikke (${e}) — viser lokale filer.`);
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
			} else {
				feiltekst = String(e);
			}
		} finally {
			laster = false;
		}
	}

	async function hentServerBilder(): Promise<GalleriBilde[]> {
		if (!app.detalj) return [];
		const res = await fetch(prosjektUrl(app.detalj.year, app.detalj.name, 'bilder'));
		if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
		const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
		const ut: GalleriBilde[] = [];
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
				const b = obj as Bilde;
				ut.push({
					file: b.file,
					subfolder: b.subfolder,
					raw: b.raw,
					rating: b.rating,
					flag: b.flag,
					tags: b.tags,
					src: b.preview
						? prosjektUrl(app.detalj.year, app.detalj.name, `preview/${b.preview}`)
						: null,
					kilde: 'server',
					opplastet: true
				});
			}
		}
		return ut;
	}

	async function hentLokaleBilder(): Promise<GalleriBilde[]> {
		if (!app.detalj) return [];
		const lokale = await invoke<{
			file: string;
			subfolder: string;
			raw: boolean;
			rating: number;
			flag: boolean;
			tags: string[];
			uploaded: boolean;
		}[]>('list_local_bilder', {
			dir: app.dir,
			year: app.detalj.year,
			project: app.detalj.name
		});
		return lokale.map((l) => {
			const sti = lokalSti(l);
			return {
				file: l.file,
				subfolder: l.subfolder,
				raw: l.raw,
				rating: l.rating,
				flag: l.flag,
				tags: l.tags,
				src: sti ? `preview://localhost/?sti=${encodeURIComponent(sti)}` : null,
				kilde: 'lokal',
				opplastet: l.uploaded
			} satisfies GalleriBilde;
		});
	}

	async function settMeta(b: GalleriBilde, rating: number, flag: boolean) {
		if (!app.detalj) return;
		const gammel = b.rating;
		const gammelFlag = b.flag;
		b.rating = rating;
		b.flag = flag;
		const tags = b.tags;
		try {
			// 1. Lokal sidecar — alltid (biblioteket er kilden når serveren er borte)
			try {
				await invoke('oppdater_lokal_meta', {
					dir: app.dir,
					year: app.detalj.year,
					project: app.detalj.name,
					subfolder: b.subfolder,
					file: b.file,
					rating,
					tags,
					flag
				});
			} catch {
				// Filen kan ligge kun på serveren — serveren vinner
			}

			// 2. Serveren: lokale filer pushes først hvis de mangler der, så meta
			if (erOnline()) {
				if (b.kilde === 'lokal' && !b.opplastet) {
					await invoke('push_fil', {
						dir: app.dir,
						year: app.detalj.year,
						project: app.detalj.name,
						subfolder: b.subfolder,
						file: b.file,
						injectUrl: app.injectUrl
					});
					b.opplastet = true;
				}
				if (b.kilde === 'server' || b.opplastet) {
					const res = await fetch(prosjektUrl(app.detalj.year, app.detalj.name, 'meta'), {
						method: 'POST',
						headers: { 'content-type': 'application/json' },
						body: JSON.stringify({
							file: b.file,
							subfolder: b.subfolder,
							rating,
							tags,
							flag
						})
					});
					if (!res.ok) throw new Error(`HTTP ${res.status}`);
				}
			}
		} catch (e) {
			b.rating = gammel;
			b.flag = gammelFlag;
			addLog(`Kunne ikke lagre vurdering: ${e}`);
		}
	}

	$effect(() => {
		if (app.detalj) {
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
		<p class="tom">Prosjektet finnes verken lokalt eller på serveren.</p>
	{:else if feiltekst}
		<p class="feil">Kunne ikke hente bilder: {feiltekst}</p>
	{:else if bilder.length === 0 && !laster}
		<p class="tom">Ingen bilder ennå.</p>
	{:else}
		<div class="row verktoy">
			<Checkbox id="vis-raa" bind:checked={visRaa} />
			<Label for="vis-raa">Vis råfiler (RAF)</Label>
			<span class="hint">
				Stjerner = vurdering · ⛔ = avvis · 🚩 = plukket ·
				{bilderKilde === 'lokal' ? 'lokale previews' : 'previews fra serveren'}
			</span>
		</div>
		<div class="galleri">
			{#each bilder.filter((b) => visRaa || !b.raw) as b (b.subfolder + '/' + b.file)}
				<figure>
					{#if b.src}
						<img src={b.src} alt={b.file} loading="lazy" />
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
