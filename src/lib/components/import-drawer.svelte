<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { FolderInputIcon, LoaderCircleIcon, SettingsIcon, XIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Input } from '@ui-sdk/svelte/input';
	import {
		app,
		addLog,
		erIGang,
		startJobb,
		avsluttJobb,
		matcher,
		type FileProgress,
		type ServerProject
	} from '../appstate.svelte';
	import { Drawer, FremdriftRad, StatusIkon } from '@arnstadfredrik/bilde-ui';
	import {
		Dialog,
		DialogBackdrop,
		DialogContent,
		DialogTitle,
		DialogClose
	} from '@ui-sdk/svelte/dialog';
	import { CameraIcon, FolderIcon, HardDriveIcon, MemoryStickIcon, UsbIcon } from '@lucide/svelte';

	/** Kildekort-uttrykk for modalen: ikon + navn etter kildestrengen. */
	const kilde = $derived.by(() => {
		const kilde = app.drawer?.source ?? '';
		const filer = app.drawer?.files ?? null;
		if (kilde === 'kamera') {
			return { navn: app.cameraName || 'Fujifilm X-T1', type: 'Kamera · PC AutoSave', Ikon: CameraIcon };
		}
		if (!kilde && filer) {
			return { navn: `${filer.length} filer`, type: 'Filer', Ikon: FolderInputIcon };
		}
		const navn = kilde.split('/').filter(Boolean).pop() || 'Manuell sti';
		const type = kilde.startsWith('/Volumes/')
			? 'Montert volum'
			: kilde
				? 'Mappe'
				: 'Filer';
		const Ikon = kilde.includes('SD') || kilde.includes('sd')
			? MemoryStickIcon
			: kilde.toLowerCase().includes('usb')
				? UsbIcon
				: kilde.startsWith('/Volumes/')
					? HardDriveIcon
					: FolderIcon;
		return { navn, type, Ikon };
	});

	// Minimer-tilstand: holder seg mellom filer i samme økt, nullstilles
	// når en ny jobb starter
	let minimer = $state(false);
	/** Popover for opplastingsinnstillinger (null = lukket). */
	let visInnstillinger: number | null = $state(null);

	/** Desktop-status → pakkens FilFremdrift (StatusIkon velger ikon). */
	function statusTilFremdrift(f: FileProgress) {
		switch (f.state) {
			case 'downloading':
				return {
					status: 'opplaster' as const,
					detalj: 'Laster fra kamera',
					opplastet: f.total ? Math.round((f.done * 100) / f.total) : undefined
				};
			case 'importert':
				return { status: 'lagret' as const, detalj: 'Importert lokalt' };
			case 'hasher':
				return { status: 'leser' as const, detalj: 'Beregner hash' };
			case 'laster-opp':
				return {
					status: 'opplaster' as const,
					detalj: 'Laster opp',
					opplastet: f.total ? Math.round((f.done * 100) / f.total) : undefined
				};
			case 'ferdig':
				return { status: 'staget' as const, detalj: 'Lastet opp' };
			case 'skipped':
				return { status: 'duplikat' as const, detalj: f.årsak ?? 'Hoppet over' };
			case 'feilet':
				return { status: 'feilet' as const, detalj: f.årsak ?? 'Feilet' };
		}
	}

	/** Norsk status-tekst per rad (detalj overstyrer der den finnes). */
	function statusTekst(f: FileProgress): string {
		switch (f.state) {
			case 'downloading':
				return `Laster fra kamera ${prosent(f)}`;
			case 'importert':
				return 'Importert lokalt';
			case 'hasher':
				return 'Beregner hash …';
			case 'laster-opp':
				return `Laster opp ${prosent(f)}`;
			case 'ferdig':
				return 'Lastet opp til serveren';
			case 'skipped':
				return f.årsak ?? 'Hoppet over';
			case 'feilet':
				return f.årsak ?? 'Feilet';
		}
	}

	function prosent(f: FileProgress): string {
		return f.total ? `${Math.round((f.done * 100) / f.total)} %` : '…';
	}

	// Prosjektvalg i draweren (fuzzy: navn eller år, subsekvens)
	let sok = $state('');
	let valgt = $state<{ year: number | null; name: string } | null>(null);

	const kandidater = $derived.by(() => {
		// Slå sammen lokale og server-prosjekter; år-badge
		const ut = new Map<string, { year: number; name: string; imageCount: number | null }>();
		for (const sp of app.serverProjects) {
			ut.set(`${sp.year}|${sp.name}`, sp);
		}
		for (const p of app.projects) {
			const n = `${p.year}|${p.name}`;
			if (!ut.has(n)) ut.set(n, { year: p.year, name: p.name, imageCount: p.files });
		}
		return [...ut.values()]
			.filter((sp) => matcher(sp.name, sp.year, sok))
			.sort((a, b) => b.year - a.year || a.name.localeCompare(b.name))
			.slice(0, 12);
	});

	/** Valgt eksisterende treffer søket — ellers er dette et nytt prosjekt. */
	const erNytt = $derived(sok.trim().length > 0 && !kandidater.some((k) => k.name === sok.trim()));

	function velg(name: string, year: number | null) {
		valgt = { name, year };
		sok = name;
	}

	function startFraDrawer() {
		if (!app.drawer) return;
		// Nytt prosjekt (erNytt) har ingen valgt kandidat — navnet kommer fra
		// søkefeltet; år fra valgt kandidat, ellers år-feltet, ellers fra bilde
		const navn = (valgt?.name ?? sok.trim()).trim();
		if (!navn) return;
		const { source, files } = app.drawer;
		const project = navn;
		const ar = valgt?.year ?? (app.yearText.trim() ? Number(app.yearText.trim()) : null);
		app.project = project;
		app.phase = 'downloading';
		app.currentFiles = [];
		app.errorText = '';
		minimer = false;
		app.drawer = { modus: 'kjorer', source, files };
		// Kamera: PC AutoSave-synk med valgt prosjekt — bildene lander
		// direkte i <aar>/<prosjekt>/ (ingen staging).
		if (source === 'kamera') {
			startJobb('kamera', project, ar);
			invoke('start_sync', {
				dir: app.dir,
				project,
				year: ar,
				clientName: app.clientName || null,
				injectUrl: app.injectUrl || null,
				samtidighet: app.opplastingsSamtidighet
			}).catch((e) => {
				app.phase = 'failed';
				app.errorText = String(e);
				avsluttJobb('feilet', null, app.errorText);
				addLog(`Feil: ${app.errorText}`);
			});
			return;
		}
		startJobb(files ? 'filer' : 'mappe', project, ar);
		if (files) {
			invoke('import_files', {
				files,
				dir: app.dir,
				project,
				year: ar,
				clientName: app.clientName || null,
				injectUrl: app.injectUrl || null,
				samtidighet: app.opplastingsSamtidighet
			}).catch((e) => {
				app.phase = 'failed';
				app.errorText = String(e);
				avsluttJobb('feilet', null, app.errorText);
				addLog(`Feil: ${app.errorText}`);
			});
		} else {
			invoke('import_folder', {
				sourceDir: source,
				dir: app.dir,
				project,
				year: ar,
				clientName: app.clientName || null,
				injectUrl: app.injectUrl || null,
				samtidighet: app.opplastingsSamtidighet
			}).catch((e) => {
				app.phase = 'failed';
				app.errorText = String(e);
				avsluttJobb('feilet', null, app.errorText);
				addLog(`Feil: ${app.errorText}`);
			});
		}
	}

	function flyttStaging() {
		if (!app.staging || !valgt) return;
		const staging = app.staging;
		app.staging = null;
		app.project = valgt.name;
		app.phase = 'pushing';
		app.statusText = `Flytter til ${valgt.name} …`;
		startJobb('mappe', valgt.name, valgt.year ?? staging.year);
		invoke('assign_staging', {
			staging: staging.path,
			dir: app.dir,
			project: valgt.name,
			year: valgt.year ?? staging.year,
			injectUrl: app.injectUrl || null
		}).catch((e) => {
			app.phase = 'failed';
			app.errorText = String(e);
			avsluttJobb('feilet', null, app.errorText);
			addLog(`Feil: ${app.errorText}`);
		});
	}

	/** Hvor mange filer er fullt håndtert (lastet opp / hoppet over). */
	const ferdige = $derived(
		app.currentFiles.filter((f) => f.state === 'ferdig' || f.state === 'skipped').length
	);

	/** Totalfremdrift: importert+ opplastede teller, i fil-steps. */
	const totalFremdrift = $derived.by(() => {
		if (app.currentFiles.length === 0) return null;
		// Kameraet lister antall fr nedlastingen — N er da kjent fra start
		const total = Math.max(app.kameraTotal ?? 0, app.currentFiles.length) * 2;
		const poeng = app.currentFiles.reduce((a, f) => {
			// ferdig=2 (importert+opplastet), importert/hash/laster-opp=1, skipped=2
			if (f.state === 'ferdig' || f.state === 'skipped') return a + 2;
			return a + 1;
		}, 0);
		return Math.round((poeng * 100) / total);
	});

	const totalTekst = $derived.by(() => {
		const antall = Math.max(app.kameraTotal ?? 0, app.currentFiles.length);
		const lastetOpp = app.currentFiles.filter((f) => f.state === 'ferdig').length;
		const importert = app.currentFiles.filter((f) => f.state === 'importert').length;
		if (lastetOpp === antall && antall > 0) return `Alt lastet opp (${antall})`;
		const deler = [`Importert ${app.currentFiles.length - importert}/${antall}`];
		if (lastetOpp > 0) deler.push(`Opplastet ${lastetOpp}`);
		return deler.join(' · ');
	});

	$effect(() => {
		// Ny drawer-økt: nullstill valget og vis innholdet
		if (app.drawer?.modus === 'klar') {
			sok = '';
			valgt = null;
			minimer = false;
		}
	});

	function lukk() {
		app.drawer = null;
	}

	/** Modalens åpen-tilstand følger drawerens klar-modus. */
	let klarApen = $state(false);
	$effect(() => {
		klarApen = app.drawer?.modus === 'klar';
	});
</script>

{#if app.drawer?.modus === 'klar'}
	<Dialog
		bind:open={klarApen}
		onOpenChange={(a) => {
			if (!a) lukk();
		}}
	>
		<DialogBackdrop />
		<DialogContent class="import-modal">
			<div class="modal-hode">
				<DialogTitle class="modal-tittel">Importer til prosjekt</DialogTitle>
				<DialogClose aria-label="Lukk" onclick={lukk}>
					<XIcon size={14} aria-hidden="true" />
				</DialogClose>
			</div>

			<!-- Kildekort: samme kort som i kildelisten -->
			<div class="kilde-kort" data-slot="kort">
				<span class="kilde-ikon"><kilde.Ikon aria-hidden="true" /></span>
				<span class="kilde-navn">{kilde.navn}</span>
				<span class="kilde-type">{kilde.type}</span>
			</div>

			{#if !app.drawer.files && !app.drawer.source}
				<Input
					bind:value={app.drawer.source}
					placeholder="Sti til mappe, f.eks. /Volumes/SD-kort"
					aria-label="Kildemappe"
					autocomplete="off"
				/>
			{:else if app.drawer.files}
				<p class="hint">{app.drawer.files.length} filer skal importeres:</p>
				<ul class="fil-liste">
					{#each app.drawer.files.slice(0, 8) as fil (fil)}
						<li>{fil.split('/').pop()}</li>
					{/each}
					{#if app.drawer.files.length > 8}
						<li class="fler">+ {app.drawer.files.length - 8} flere …</li>
					{/if}
				</ul>
			{:else if app.drawer.source !== 'kamera'}
				<p class="hint">Kilde: {app.drawer.source}</p>
			{:else}
				<p class="hint">
					Kameraet overfører til Mac-en mens synken kjører — bildene
					ligger i prosjektet fra første bilde.
				</p>
			{/if}

			<div class="innhold">
				<Input
					bind:value={sok}
					placeholder="Prosjektnavn — søk eller skriv nytt"
					aria-label="Prosjektnavn"
					autocomplete="off"
				/>
				{#if kandidater.length > 0}
					<ul class="kandidater">
						{#each kandidater as k (k.year + k.name)}
							<li>
								<button
									class="kandidat {valgt?.name === k.name ? 'valgt' : ''}"
									onclick={() => velg(k.name, k.year)}
								>
									<span class="knavn">{k.name}</span>
									<span class="aar-badge">{k.year}</span>
								</button>
							</li>
						{/each}
					</ul>
				{:else if sok.trim()}
					<p class="hint">Ingen treff — «{sok.trim()}» blir et nytt prosjekt.</p>
				{/if}
				{#if erNytt}
					<p class="nytt">
						Nytt prosjekt: <strong>{sok.trim()}</strong>
						<span class="aar-badge">{app.yearText.trim() || 'år fra bilde'}</span>
					</p>
				{/if}
			</div>

			<div class="modal-fot">
				<label class="samtidighet">
					Opplastinger samtidig
					<select
						bind:value={app.opplastingsSamtidighet}
						aria-label="Samtidige opplastinger til serveren"
					>
						{#each [1, 2, 3, 4, 5] as n}
							<option value={n}>{n}</option>
						{/each}
					</select>
				</label>
				<Button
					variant="solid"
					data-variant="solid"
					disabled={(!valgt && !erNytt) ||
						!sok.trim() ||
						(!app.drawer.files && !app.drawer.source.trim())}
					onclick={startFraDrawer}
				>
					Start import
				</Button>
			</div>
		</DialogContent>
	</Dialog>
{:else if app.drawer || app.staging || app.phase === 'downloading' || app.phase === 'pushing' || app.phase === 'waiting' || app.phase === 'connected' || app.phase === 'registered'}
	<Drawer ariaLabel="Importstatus" dataFase={app.phase} minimerbar bind:minimer>
		{#snippet tittel()}
			{#if erIGang()}<LoaderCircleIcon class="spin" aria-hidden="true" />{/if}
			{#if app.staging}
				Velg prosjekt — {app.staging.files} filer venter
			{:else}
				{app.statusText}
			{/if}
		{/snippet}
		{#snippet verktoy()}
			{#if visInnstillinger !== null}
				<div class="samtidighet-popover" role="dialog" aria-label="Opplastingsinnstillinger">
					<label>
						Opplastinger samtidig
						<select bind:value={app.opplastingsSamtidighet} aria-label="Samtidige opplastinger">
							{#each [1, 2, 3, 4, 5] as n}
								<option value={n}>{n}</option>
							{/each}
						</select>
					</label>
					<p class="hint">Standard 3. Lagres i innstillingene.</p>
				</div>
			{/if}
			<button
				class="lukk"
				aria-label="Opplastingsinnstillinger"
				aria-expanded={visInnstillinger !== null}
				onclick={() => (visInnstillinger = visInnstillinger === null ? 1 : null)}
			>
				<SettingsIcon size={14} aria-hidden="true" />
			</button>
			{#if !app.staging && app.phase !== 'downloading' && app.phase !== 'pushing'}
				<button class="lukk" aria-label="Lukk" onclick={lukk}>
					<XIcon size={14} aria-hidden="true" />
				</button>
			{/if}
		{/snippet}
		{#snippet under()}
			<!-- Status i toppen: synlig også når draweren er minimert -->
			{#if app.currentFiles.length > 0}
				<div class="statusfelt">
					{#if totalFremdrift !== null}
						<FremdriftRad verdi={totalFremdrift} maks={100} tekst={totalTekst} detaljer={app.statusText} />
					{/if}
				</div>
			{/if}
		{/snippet}

		<!-- Staging: kilder uten prosjekt — velg målet og flytt -->
		{#if app.staging}
			<div class="innhold">
				<p class="hint">
					Filene ligger i {app.staging.path.split('/').slice(-2).join('/')} — velg
					prosjekt så flyttes de dit (og lastes opp hvis du er online).
				</p>
				<Input
					bind:value={sok}
					placeholder="Prosjektnavn — søk eller skriv nytt"
					aria-label="Prosjektnavn for staging"
					autocomplete="off"
				/>
				{#if kandidater.length > 0}
					<ul class="kandidater">
						{#each kandidater as k (k.year + k.name)}
							<li>
								<button
									class="kandidat {valgt?.name === k.name ? 'valgt' : ''}"
									onclick={() => velg(k.name, k.year)}
								>
									<span class="knavn">{k.name}</span>
									<span class="aar-badge">{k.year}</span>
								</button>
							</li>
						{/each}
					</ul>
				{:else if sok.trim()}
					<p class="hint">Ingen treff — «{sok.trim()}» blir et nytt prosjekt.</p>
				{/if}
				{#if erNytt}
					<p class="nytt">
						Nytt prosjekt: <strong>{sok.trim()}</strong>
						<span class="aar-badge">{app.staging.year}</span>
					</p>
				{/if}
				<Button
					variant="solid"
					data-variant="solid"
					disabled={!valgt || !valgt.name.trim()}
					onclick={flyttStaging}
				>
					Flytt til prosjekt
				</Button>
			</div>
		{/if}

		<!-- Kjører: statusliste med thumbnails og status per fil (som bilde-inject) -->
		{#if app.currentFiles.length > 0}
			<ul class="statusliste">
				{#each app.currentFiles as f (f.sti ?? f.name)}
					<li>
						<span class="thumb">
							{#if f.sti && !f.thumbFeilet}
								<img
									src={`preview://localhost/?sti=${encodeURIComponent(f.sti)}`}
									alt=""
									loading="lazy"
									onerror={() => (f.thumbFeilet = true)}
								/>
							{:else}
								<StatusIkon fremdrift={undefined} busy={erIGang()} />
							{/if}
						</span>
						<span class="rad-tekst">
							<span class="filnavn" title={f.sti ?? f.name}>{f.name}</span>
							<span class="status-tekst" data-status={statusTilFremdrift(f).status}>
								{statusTekst(f)}
							</span>
						</span>
						<StatusIkon fremdrift={statusTilFremdrift(f)} busy={erIGang()} />
					</li>
				{/each}
			</ul>
		{/if}

		{#if app.phase === 'waiting' || app.phase === 'registered'}
			<p class="hint innhold">
				På kameraet: velg PC AUTO SAVE i WIRELESS TRANSFER-menyen og bekreft.
			</p>
		{/if}
	</Drawer>
{/if}

<style>
	.statusfelt {
		padding: 0.35rem 0 0.15rem;
	}

	.lukk {
		border: none;
		background: none;
		color: var(--ui-muted-foreground);
		cursor: pointer;
		padding: 0.2rem;
		border-radius: var(--ui-radius);
		display: inline-flex;
	}

	.lukk:hover {
		background: var(--ui-muted);
		color: var(--ui-foreground);
	}

	:global(.drawer .hode svg.spin),
	:global(svg.spin) {
		width: 0.9rem;
		height: 0.9rem;
		flex: none;
		animation: roter 1.2s linear infinite;
	}

	@keyframes roter {
		to {
			transform: rotate(360deg);
		}
	}

	.innhold {
		padding: 0.75rem;
		display: flex;
		flex-direction: column;
		gap: 0.5rem;
		overflow-y: auto;
	}

	.hint {
		margin: 0;
		color: var(--ui-muted-foreground);
		font-size: 0.8rem;
	}

	.kandidater {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 0.15rem;
		max-height: 12rem;
		overflow-y: auto;
	}

	.kandidat {
		width: 100%;
		display: flex;
		align-items: center;
		gap: 0.5rem;
		padding: 0.35rem 0.5rem;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		font-size: 0.85rem;
		cursor: pointer;
		border-radius: var(--ui-radius);
		text-align: left;
		transition: background 0.15s ease;
	}

	.kandidat:hover,
	.kandidat:focus-visible {
		background: var(--ui-muted);
	}

	.kandidat.valgt {
		background: var(--ui-primary);
		color: var(--ui-primary-foreground);
	}

	.knavn {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.aar-badge {
		font-size: 0.72rem;
		font-weight: 600;
		color: var(--ui-muted-foreground);
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		padding: 0.05rem 0.45rem;
		flex: none;
	}

	.kandidat.valgt .aar-badge {
		color: var(--ui-primary-foreground);
		border-color: var(--ui-primary-foreground);
	}

	.nytt {
		margin: 0;
		font-size: 0.85rem;
	}

	.statusliste {
		list-style: none;
		margin: 0;
		padding: 0.5rem 0.75rem 0.75rem;
		display: flex;
		flex-direction: column;
		gap: 0.2rem;
		overflow-y: auto;
		font-size: 0.8rem;
	}

	.statusliste li {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	.rad-tekst {
		display: flex;
		flex-direction: column;
		min-width: 0;
		flex: 1;
	}

	.status-tekst {
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
	}

	.status-tekst[data-status='ferdig'],
	.status-tekst[data-status='staget'] {
		color: var(--ui-primary);
	}

	.status-tekst[data-status='feilet'] {
		color: var(--ui-destructive);
	}

	.status-tekst[data-status='duplikat'] {
		color: var(--ui-warning, #b45309);
	}

	.thumb {
		flex: none;
		width: 2.4rem;
		height: 1.7rem;
		border-radius: 0.25rem;
		background: var(--ui-muted);
		overflow: hidden;
		display: grid;
		place-items: center;
	}

	.thumb img {
		width: 100%;
		height: 100%;
		object-fit: cover;
		display: block;
	}

	.filnavn {
		flex: none;
		font-family: var(--ui-font-mono, ui-monospace, monospace);
		font-size: 0.78rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		max-width: 100%;
	}
	/* Import-modal (klar-modus): kildekort + prosjektvalg + fil-liste */
	:global([data-slot='dialog-content'].import-modal) {
		width: min(34rem, calc(100vw - 3rem));
		display: flex;
		flex-direction: column;
		gap: 0.9rem;
	}

	.modal-hode {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}

	:global(.modal-tittel) {
		flex: 1;
		margin: 0;
		font-size: 1.05rem;
	}

	.modal-hode :global([aria-label='Lukk']) {
		display: inline-flex;
		padding: 0.25rem;
		border: none;
		background: none;
		border-radius: var(--ui-radius);
		color: var(--ui-muted-foreground);
		cursor: pointer;
	}

	.kilde-kort {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.7rem 0.9rem;
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
	}

	.kilde-ikon {
		display: grid;
		place-items: center;
		width: 2.2rem;
		height: 2.2rem;
		border-radius: var(--ui-radius);
		background: var(--ui-muted);
	}

	.kilde-ikon :global(svg) {
		width: 1.2rem;
		height: 1.2rem;
	}

	.kilde-navn {
		flex: 1;
		font-weight: 600;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.kilde-type {
		font-size: 0.72rem;
		color: var(--ui-muted-foreground);
		text-transform: uppercase;
		letter-spacing: 0.06em;
	}

	.fil-liste {
		list-style: none;
		margin: 0;
		padding: 0.4rem 0.6rem;
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
		max-height: 9rem;
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: 0.2rem;
		font-size: 0.8rem;
		font-family: var(--ui-font-mono, ui-monospace, monospace);
	}

	.fil-liste .fler {
		color: var(--ui-muted-foreground);
	}

	.samtidighet-popover {
		position: fixed;
		top: 52px;
		right: 14px;
		z-index: 10;
		background: var(--ui-card, #1a1a1a);
		border: 1px solid var(--ui-border, #333);
		border-radius: 10px;
		padding: 10px 12px;
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 12px;
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.4);
	}
	.samtidighet-popover label {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.samtidighet-popover select {
		background: var(--ui-background, #111);
		color: var(--ui-foreground, #eee);
		border: 1px solid var(--ui-border, #333);
		border-radius: 6px;
		padding: 3px 6px;
	}
	.modal-fot {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.samtidighet {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 12px;
		opacity: 0.8;
	}
	.samtidighet select {
		background: var(--card, #1a1a1a);
		color: var(--foreground, #eee);
		border: 1px solid var(--border, #333);
		border-radius: 6px;
		padding: 4px 6px;
		font-size: 12px;
	}

</style>
