<script lang="ts">
	import { Channel, invoke } from '@tauri-apps/api/core';
	import {
		ChevronLeftIcon,
		ChevronRightIcon,
		CopyIcon,
		RotateCcwIcon,
		RotateCwIcon
	} from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from '@ui-sdk/svelte/dialog';
	import { app, addLog, erOnline, prosjektUrl, type Bilde } from '../appstate.svelte';
	import { BildeGrid, BildeKort, BildeRating, Breadcrumbs, Filterbar } from '@arnstadfredrik/bilde-ui';
	import AvvisKnapp from './prosjekt/avvis-knapp.svelte';
	import BeholdKnapp from './prosjekt/behold-knapp.svelte';

	type GalleriBilde = {
		file: string;
		subfolder: string;
		raw: boolean;
		rating: number;
		flag: boolean;
		tags: string[];
		rotasjon: number;
		src: string | null;
		/** Samme innhold (SHA-256) finnes også her — serverens duplikatinfo. */
		duplikatAv: string | null;
		/** Server-prosjekt: meta går rett til serveren. Lokalt: sidecar + push. */
		kilde: 'server' | 'lokal';
		opplastet: boolean;
	};

	let bilder = $state<GalleriBilde[]>([]);
	let laster = $state(false);
	let feiltekst = $state('');
	// Filterbar (kopiert fra bilde-inject)
	let minRating = $state(0);
	let flagModus = $state<'alle' | 'flagget' | 'uflagget'>('alle');
	let visAvviste = $state(false);
	let kunRaw = $state(true);
	// Storvisning: åpen + indeks i vist liste
	let viewerApen = $state(false);
	let viewerIndex = $state(0);

	const lokalKopi = $derived(
		app.projects.find(
			(p) => app.detalj && p.name === app.detalj.name && p.year === app.detalj.year
		) ?? null
	);
	let bilderKilde = $state<'server' | 'lokal'>('lokal');
	/** Nøkler (subfolder/file) for bildene som ligger lokalt — brukes til
	 * å skille lokale fra server-only bilder i utfyllingen. */
	let lokaleNokler = $state<Set<string>>(new Set());

	const kanVise = $derived(
		app.detalj !== null && (lokalKopi !== null || (app.detalj.onServer && erOnline()))
	);

	const synlige = $derived(
		bilder.filter((b) => {
			if (kunRaw && !b.raw) return false;
			if (!visAvviste && b.rating === -1) return false;
			if (minRating > 0 && (b.rating < minRating || b.rating === -1)) return false;
			if (flagModus === 'flagget' && !b.flag) return false;
			if (flagModus === 'uflagget' && b.flag) return false;
			return true;
		})
	);
	const current = $derived(synlige[viewerIndex] ?? null);

	// Holder viewer-indeksen i fanget når filteret endres
	$effect(() => {
		if (viewerIndex >= synlige.length) viewerIndex = Math.max(0, synlige.length - 1);
	});

	function lokalSti(b: { subfolder: string; file: string }): string | null {
		if (!app.detalj || !app.dir) return null;
		return `${app.dir}/${app.detalj.year}/${app.detalj.name}/${b.subfolder}/${b.file}`;
	}

	/** Server-previews hentes også via preview-protokollen (ureq i Rust). */
	function serverPreviewUrl(b: { preview?: string | null }): string | null {
		if (!app.detalj || !b.preview) return null;
		const url = prosjektUrl(app.detalj.year, app.detalj.name, `preview/${b.preview}`);
		return `preview://localhost/?url=${encodeURIComponent(url)}`;
	}

	/** Server-bildene som ikke ligger lokalt, legges til fortløpende
	 * (async — appen er allerede brukbar med lokale previews). */
	async function fyllUtFraServer() {
		if (!app.detalj) return;
		const kanal = new Channel<Bilde>();
		kanal.onmessage = (b) => {
			const nokkel = `${b.subfolder}/${b.file}`;
			if (lokaleNokler.has(nokkel)) {
				// Finnes lokalt — bare duplikat-info kan komme fra serveren
				const eksisterende = bilder.find(
					(x) => `${x.subfolder}/${x.file}` === nokkel
				);
				if (eksisterende && b.duplikatAv && !eksisterende.duplikatAv) {
					eksisterende.duplikatAv = b.duplikatAv;
				}
				return;
			}
			bilder.push({
				file: b.file,
				subfolder: b.subfolder,
				raw: b.raw,
				rating: b.rating,
				flag: b.flag,
				tags: b.tags,
				rotasjon: b.rotasjon ?? 0,
				src: serverPreviewUrl(b),
				duplikatAv: b.duplikatAv ?? null,
				kilde: 'server',
				opplastet: true
			});
		};
		await invoke<number>('hent_server_bilder', {
			injectUrl: app.injectUrl,
			year: app.detalj.year,
			project: app.detalj.name,
			onBilde: kanal
		});
	}

	async function hentBilder() {
		if (!app.detalj) return;
		laster = true;
		feiltekst = '';
		bilder = [];
		viewerApen = false;
		try {
			if (lokalKopi) {
				// LOKAL FØRST: bildene ligger på disken — lokale previews er
				// umiddelbare og hentes fra disk, ikke over nett.
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
				lokaleNokler = new Set(bilder.map((b) => `${b.subfolder}/${b.file}`));
				// Server-bilder som ikke ligger lokalt (og duplikat-info) hentes
				// async i bakgrunnen og legges til fortløpende
				if (app.detalj.onServer && erOnline()) {
					fyllUtFraServer()
						.catch((e) => addLog(`Kunne ikke hente server-bilder: ${e}`))
						.finally(() => (laster = false));
				}
			} else if (app.detalj.onServer && erOnline()) {
				bilderKilde = 'server';
				// Rust sender hvert bilde via Channel idet NDJSON-linjen
				// ankommer — grid-et bygges fortløpende uten å blokkere
				const kanal = new Channel<Bilde>();
				kanal.onmessage = (b) => {
					bilder.push({
						file: b.file,
						subfolder: b.subfolder,
						raw: b.raw,
						rating: b.rating,
						flag: b.flag,
						tags: b.tags,
						rotasjon: b.rotasjon ?? 0,
						src: serverPreviewUrl(b),
						duplikatAv: b.duplikatAv ?? null,
						kilde: 'server',
						opplastet: true
					});
				};
				await invoke<number>('hent_server_bilder', {
					injectUrl: app.injectUrl,
					year: app.detalj.year,
					project: app.detalj.name,
					onBilde: kanal
				});
			} else {
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
			}
		} catch (e) {
			// Serveren kan være utilgjengelig — fall tilbake til lokalt bibliotek
			if (lokalKopi) {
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
				rotasjon: 0,
				src: sti ? `preview://localhost/?sti=${encodeURIComponent(sti)}` : null,
				duplikatAv: null,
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
					await invoke('server_meta', {
						injectUrl: app.injectUrl,
						year: app.detalj.year,
						project: app.detalj.name,
						file: b.file,
						subfolder: b.subfolder,
						rating,
						tags,
						flag
					});
				}
			}
		} catch (e) {
			b.rating = gammel;
			b.flag = gammelFlag;
			addLog(`Kunne ikke lagre vurdering: ${e}`);
		}
	}

	/* ---------------- storvisning ---------------- */

	function apneStorvisning(index: number) {
		viewerIndex = index;
		viewerApen = true;
	}

	function stepViewer(delta: number) {
		const neste = viewerIndex + delta;
		if (neste >= 0 && neste < synlige.length) viewerIndex = neste;
	}

	async function roter(delta: number) {
		if (!current) return;
		// Visningsrotasjon i sesjonen; server-prosjekter lagres via /roter
		current.rotasjon = (((current.rotasjon + delta) % 360) + 360) % 360;
		if (current.kilde === 'server' && erOnline()) {
			try {
				const rotasjon = await invoke<number>('server_roter', {
					injectUrl: app.injectUrl,
					year: app.detalj?.year,
					project: app.detalj?.name,
					file: current.file,
					subfolder: current.subfolder,
					delta
				});
				current.rotasjon = rotasjon;
			} catch (e) {
				addLog(`Kunne ikke lagre rotasjon: ${e}`);
			}
		}
	}

	/** Avvis/behold flytter videre til neste (kun når tilstanden SETTES). */
	function avvisOgGaaVidere(b: GalleriBilde) {
		const satt = b.rating !== -1;
		settMeta(b, b.rating === -1 ? 0 : -1, b.flag);
		if (satt) stepViewer(1);
	}

	function beholdOgGaaVidere(b: GalleriBilde) {
		const satt = !(b.flag && b.rating !== -1);
		settMeta(b, b.rating, !(b.flag && b.rating !== -1));
		if (satt) stepViewer(1);
	}

	const erTouch =
		typeof matchMedia !== 'undefined' &&
		(matchMedia('(hover: none)').matches || matchMedia('(pointer: coarse)').matches);

	function isTextField(target: EventTarget | null): boolean {
		if (!(target instanceof HTMLElement)) return false;
		return (
			target.tagName === 'INPUT' ||
			target.tagName === 'TEXTAREA' ||
			target.tagName === 'SELECT' ||
			target.isContentEditable
		);
	}

	function handleKeydown(event: KeyboardEvent) {
		// Alle hurtigtaster gjelder kun i storskjermvisningen — i grid-et
		// skal piltastene ikke gjøre noe
		if (!viewerApen || event.defaultPrevented || isTextField(event.target)) return;
		if (event.key === 'ArrowRight') stepViewer(1);
		else if (event.key === 'ArrowLeft') stepViewer(-1);
		else if (/^[0-5]$/.test(event.key) && current) {
			settMeta(current, Number(event.key), current.flag);
		} else if (event.key === 'x' && current) {
			avvisOgGaaVidere(current);
		} else if (event.key === 'v' && current) {
			beholdOgGaaVidere(current);
		} else if (event.key === 'r' && current) {
			roter(90);
		} else if (event.key === 'R' && current) {
			roter(-90);
		} else return;
		event.preventDefault();
	}

	$effect(() => {
		if (app.detalj) {
			hentBilder();
		}
	});
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="stack">
	<div class="topp">
		<Breadcrumbs
			sti={[
				{ tekst: 'Prosjekter', onVelg: () => (app.detalj = null) },
				{ tekst: String(app.detalj?.year ?? '') },
				{ tekst: app.detalj?.name ?? '', aktiv: true }
			]}
		/>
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
			<Filterbar bind:minRating bind:flagModus bind:visAvviste bind:kunRaw />
			<span class="hint">
				{synlige.length} av {bilder.length} vist ·
				{bilderKilde === 'lokal' ? 'lokale previews' : 'previews fra serveren'} ·
				klikk for storvisning
			</span>
		</div>
		<BildeGrid>
			{#each synlige as b, index (b.subfolder + '/' + b.file)}
				<BildeKort
					filnavn={b.file}
					src={b.src}
					avvist={b.rating === -1}
					valgt={b.flag}
					eager={index < 12}
					filnavnKlasse={b.raw ? 'raafil' : ''}
					onAapne={() => apneStorvisning(index)}
				>
					{#snippet meta()}
						{#if b.rating === -1}
							<span class="merke feil-merke">Avvist</span>
						{:else}
							<span class="merke {b.rating > 0 ? 'ok' : ''}">
								{b.rating > 0 ? `${b.rating}★` : 'ikke vurdert'}
							</span>
						{/if}
						{#if b.flag}
							<span class="merke ok">🚩 Valgt</span>
						{/if}
						{#if b.duplikatAv}
							<span class="merke duplikat" title={`Samme innhold finnes også: ${b.duplikatAv}`}>
								<CopyIcon aria-hidden="true" size={11} /> Duplikat
							</span>
						{/if}
					{/snippet}
				</BildeKort>
			{/each}
		</BildeGrid>
	{/if}
</div>

<!-- Storvisning: navigering og hurtigtaster som bilde-inject -->
<Dialog bind:open={viewerApen}>
	<DialogBackdrop />
	<DialogContent class="storvisning">
		{#if current}
			<div class="storvisning-rad">
				<div class="stor-bilde">
					{#if current.src}
						<img
							src={current.src}
							alt={current.file}
							style="transform: rotate({current.rotasjon ?? 0}deg){(current.rotasjon ?? 0) %
								180 !==
							0
								? ' scale(1.415)'
								: ''}"
						/>
					{:else}
						<span class="ingen-preview">Ingen preview for {current.file}</span>
					{/if}
				</div>
				<div class="stor-panel">
					<DialogTitle class="stor-tittel">{current.file}</DialogTitle>
					<p class="hint">
						{current.subfolder} · bilde {viewerIndex + 1} av {synlige.length}
					</p>
					{#if current.flag && current.rating !== -1}
						<p class="merke ok stor-status">🚩 Valgt</p>
					{/if}
					{#if current.rating === -1}
						<p class="merke feil-merke stor-status">Avvist</p>
					{/if}
					{#if current.duplikatAv}
						<p class="merke duplikat" title={`Samme innhold finnes også: ${current.duplikatAv}`}>
							<CopyIcon aria-hidden="true" size={11} /> Duplikat — samme innhold:
							{current.duplikatAv}
						</p>
					{/if}

					<div class="felt">
						<span class="felt-leder">Vurdering</span>
						<BildeRating
							ariaLabel="Vurdering"
							verdi={current.rating}
							onVelg={(verdi) => settMeta(current, verdi, current.flag)}
						/>
						<span class="hint snarvei-hint">Stjerner eller 0–5 på tastaturet</span>
					</div>

					<div class="felt">
						<span class="felt-leder">Avvis / behold</span>
						<div class="row">
							<AvvisKnapp
								avvist={current.rating === -1}
								onToggle={() => avvisOgGaaVidere(current)}
							/>
							<BeholdKnapp
								valgt={current.flag && current.rating !== -1}
								onToggle={() => beholdOgGaaVidere(current)}
							/>
						</div>
						<span class="hint snarvei-hint">
							x avviser, v flagger — begge går videre til neste bilde.
						</span>
					</div>

					<div class="felt">
						<span class="felt-leder">Rotasjon</span>
						<div class="row">
							<Button
								class="liten"
								onclick={() => roter(-90)}
								aria-label="Roter mot klokken"
							>
								<RotateCcwIcon aria-hidden="true" size={14} />
							</Button>
							<Button class="liten" onclick={() => roter(90)} aria-label="Roter med klokken">
								<RotateCwIcon aria-hidden="true" size={14} />
							</Button>
							<span class="hint snarvei-hint">r med klokken, R mot klokken</span>
						</div>
					</div>

					<div class="row stor-knapper">
						<Button disabled={viewerIndex === 0} onclick={() => stepViewer(-1)}>
							<ChevronLeftIcon aria-hidden="true" size={14} />
							Forrige
						</Button>
						<Button
							disabled={viewerIndex >= synlige.length - 1}
							onclick={() => stepViewer(1)}
						>
							Neste
							<ChevronRightIcon aria-hidden="true" size={14} />
						</Button>
					</div>
				</div>
			</div>
		{/if}
	</DialogContent>
</Dialog>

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

	/* Fuji-varianter av pakkens BildeKort (målrettet via data-slot):
	   strukturen kommer fra @arnstadfredrik/bilde-ui, detaljene her. */
	:global([data-slot='bilde-kort']) {
		gap: 0.25rem;
	}

	:global([data-slot='bilde-kort'][data-avvist='true']) {
		opacity: 0.55;
	}

	:global([data-slot='bilde-kort'][data-valgt='true'] .ramme) {
		outline: 2px solid var(--ui-primary);
		outline-offset: 1px;
	}

	:global([data-slot='bilde-kort'] .ramme) {
		width: 100%;
		aspect-ratio: 3 / 2;
		border-radius: var(--ui-radius);
		background: var(--ui-muted);
	}

	:global([data-slot='bilde-kort'] .kort-filnavn) {
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
		font-family: var(--ui-font-mono, ui-monospace, monospace);
	}

	:global([data-slot='bilde-kort'] .kort-filnavn.raafil) {
		opacity: 0.6;
	}

	:global([data-slot='bilde-kort'] .kort-meta) {
		gap: 0.5rem;
	}

	.merke {
		font-size: 0.72rem;
		color: var(--ui-muted-foreground);
	}

	.merke.ok {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.stor-status {
		font-size: 0.85rem;
		margin: 0;
	}

	.merke.duplikat {
		display: inline-flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--ui-warning, #b45309);
		font-size: 0.72rem;
		font-weight: 600;
	}

	.merke.feil-merke {
		color: var(--ui-destructive);
		font-weight: 600;
	}

	.ingen-preview {
		display: grid;
		place-items: center;
		width: 100%;
		height: 100%;
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
		padding: 0.5rem;
		text-align: center;
		word-break: break-all;
	}

	:global(.storvisning) {
		width: min(64rem, calc(100vw - 3rem));
		max-height: calc(100vh - 3rem);
	}

	.storvisning-rad {
		display: flex;
		gap: 1rem;
		flex-wrap: wrap;
	}

	.stor-bilde {
		flex: 1.6;
		min-width: min(20rem, 100%);
		display: grid;
		place-items: center;
		background: var(--ui-muted);
		border-radius: var(--ui-radius);
		overflow: hidden;
		max-height: calc(100vh - 8rem);
	}

	.stor-bilde img {
		max-width: 100%;
		max-height: calc(100vh - 9rem);
		object-fit: contain;
		transition: transform 0.15s ease;
	}

	.stor-panel {
		flex: 1;
		min-width: min(14rem, 100%);
		display: flex;
		flex-direction: column;
		gap: 0.9rem;
	}

	:global(.stor-tittel) {
		font-size: 1rem;
		margin: 0;
	}

	.felt {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
	}

	.felt-leder {
		font-size: 0.75rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--ui-muted-foreground);
	}

	.snarvei-hint {
		font-size: 0.72rem;
	}

	.stor-knapper {
		margin-top: 0.4rem;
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
