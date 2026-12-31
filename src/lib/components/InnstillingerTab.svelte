<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { getVersion } from '@tauri-apps/api/app';
	import { CameraIcon, CopyIcon, FolderOpenIcon, HardDriveIcon, ListIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Checkbox } from '@ui-sdk/svelte/checkbox';
	import { Field, FieldDescription, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { Label } from '@ui-sdk/svelte/label';
	import { InnstillingerSkall, Kort, Tomt, type Innstillingsside } from '@arnstadfredrik/bilde-ui';
	import {
		app,
		addLog,
		erOnline,
		erIGang,
		lasterOppNaa,
		opplastStatus,
		startOpplastPolling,
		stoppOpplastPolling
	} from '../appstate.svelte';

	/** Versjon (fra tauri.conf, settes fra tag i CI) + byggnummer
	 * (dato + klokkeslett, satt KUN ved lokal installasjon via
	 * installer-mac.sh — release-bygg viser ikke byggraden). */
	let versjon = $state('');
	let bygg = $state(import.meta.env.VITE_BYGG_NR ?? '');
	getVersion().then((v) => (versjon = v)).catch(() => {});

	const sider: Innstillingsside[] = [
		{ nokkel: 'server', tekst: 'Server', ikon: HardDriveIcon },
		{ nokkel: 'kamera', tekst: 'Kamera', ikon: CameraIcon },
		{ nokkel: 'bibliotek', tekst: 'Bibliotek', ikon: FolderOpenIcon },
		{ nokkel: 'jobber', tekst: 'Jobber', ikon: ListIcon },
		{ nokkel: 'duplikater', tekst: 'Duplikater', ikon: CopyIcon }
	];

	let aktiv = $state('server');

	let tester = $state(false);

	/** Bakgrunnsjobb-tilstand: lest fra disk (plist finnes eller ikke). */
	let bakgrunnsjobb = $state(false);
	let bakgrunnsFeil = $state('');

	$effect(() => {
		invoke<boolean>('bakgrunnsjobb_aktiv')
			.then((aktiv) => (bakgrunnsjobb = aktiv))
			.catch(() => {});
	});

	/** Prosjekter som er delvis opplastet — vises i Jobber-fanen. */
	const delvisOpplast = $derived(
		opplastStatus.filter((s) => s.opplastet > 0 && s.opplastet < s.total)
	);

	// Poll opplastingsstatus mens Innstillinger er åpen
	$effect(() => {
		startOpplastPolling();
		return () => stoppOpplastPolling();
	});

	function erDev(): boolean {
		// Dev-build (npm run tauri dev) har debug_assertions — fantes ikke som
		// flagg her, så vis teksten kun når log-pluginen er aktiv (dev) —
		// enklest: vis alltid, teksten er riktig for dev og ufarlig ellers.
		return true;
	}

	async function bakgrunnsJobbEndret() {
		bakgrunnsFeil = '';
		try {
			await invoke('sett_bakgrunnsjobb_cmd', {
				enabled: bakgrunnsjobb,
				dir: app.dir,
				injectUrl: app.injectUrl
			});
			addLog(
				bakgrunnsjobb
					? 'Bakgrunnsopplasting satt opp (LaunchAgent, hvert 5. minutt).'
					: 'Bakgrunnsopplasting fjernet.'
			);
		} catch (e) {
			bakgrunnsFeil = String(e);
			bakgrunnsjobb = false;
			addLog(`Bakgrunnsopplasting: ${e}`);
		}
	}

	async function testTilkobling() {
		if (!erOnline()) return;
		tester = true;
		try {
			const count = await invoke<number>('refresh_tree', {
				dir: app.dir,
				injectUrl: app.injectUrl
			});
			addLog(`bilde-inject: tilkobling OK — ${count} prosjekter i treet.`);
		} catch (e) {
			addLog(`bilde-inject: tilkobling feilet — ${e}`);
		} finally {
			tester = false;
		}
	}

	type DuplikatBilde = { prosjekt: string; subfolder: string; fil: string };
	type DuplikatGruppe = { hash: string; bilder: DuplikatBilde[] };

	let henterDuplikater = $state(false);
	let duplikater = $state<DuplikatGruppe[] | null>(null);

	async function hentDuplikater() {
		if (!erOnline()) return;
		henterDuplikater = true;
		try {
			const v = await invoke<{ grupper: DuplikatGruppe[] }>('hent_duplikater', {
				injectUrl: app.injectUrl
			});
			duplikater = v.grupper;
			addLog(`Duplikater: ${v.grupper.length} gruppe(r) på serveren.`);
		} catch (e) {
			addLog(`Kunne ikke hente duplikater: ${e}`);
		} finally {
			henterDuplikater = false;
		}
	}

	type KoJobb = {
		navn: string;
		status: 'kjoerer' | 'i-ko' | 'tom';
		trengNy?: boolean;
		sist: { start: number; varighet_ms: number; status: 'ok' | 'feil' } | null;
	};

	let henterKo = $state(false);
	let jobbko = $state<KoJobb[] | null>(null);

	async function hentJobbko() {
		if (!erOnline()) return;
		henterKo = true;
		try {
			const v = await invoke<{ jobber: KoJobb[] }>('hent_jobbko', {
				injectUrl: app.injectUrl
			});
			jobbko = v.jobber;
		} catch (e) {
			addLog(`Kunne ikke hente jobbko: ${e}`);
		} finally {
			henterKo = false;
		}
	}
</script>

<InnstillingerSkall {sider} aktivNokkel={aktiv} onVelg={(nokkel) => (aktiv = nokkel)}>
	{#if aktiv === 'server'}
		<Kort tittel="bilde-inject server">
			<Field>
				<FieldLabel>Server-URL</FieldLabel>
				<Input
					bind:value={app.injectUrl}
					placeholder="http://10.0.0.5:3000"
					disabled={erIGang()}
					autocomplete="off"
					inputmode="url"
				/>
				<FieldDescription>Tom = offline (alt lagres bare lokalt)</FieldDescription>
			</Field>
			<div class="row">
				<Button
					class="liten"
					onclick={testTilkobling}
					disabled={!erOnline() || tester || erIGang()}
				>
					{tester ? 'Tester …' : 'Test tilkobling og hent prosjekt-tre'}
				</Button>
				{#if erOnline()}
					<span class="hint online">konfigurert</span>
				{/if}
			</div>
			{#if app.treeFetchedAt}
				<p class="hint">
					Prosjekt-tre sist hentet {new Date(app.treeFetchedAt * 1000).toLocaleString('nb-NO')}.
				</p>
			{/if}
		</Kort>
	{:else if aktiv === 'kamera'}
		<Kort tittel="Kamera">
			<Field>
				<FieldLabel>Klientnavn (kameraet søker etter dette)</FieldLabel>
				<Input bind:value={app.clientName} placeholder="Fredriks Mac" disabled={erIGang()} />
			</Field>
		</Kort>
	{:else if aktiv === 'bibliotek'}
		<Kort tittel="Bibliotek">
			<Field>
				<FieldLabel>Samtidige opplastinger til serveren (1–5)</FieldLabel>
				<select class="samtidighet-velger" bind:value={app.opplastingsSamtidighet} disabled={erIGang()} aria-label="Samtidige opplastinger">
					{#each [1, 2, 3, 4, 5] as n}
						<option value={n}>{n}</option>
					{/each}
				</select>
				<p class="hint">Standard 3. Antall filer som lastes opp samtidig mens importen gr.</p>
			</Field>
			<Field>
				<FieldLabel>Biblioteksrot (år/prosjekt-mapper)</FieldLabel>
				<Input bind:value={app.dir} placeholder="~/Pictures/Fuji" disabled={erIGang()} />
			</Field>
			<Field>
				<FieldLabel>Standard år (tomt = første bildes dato)</FieldLabel>
				<Input bind:value={app.yearText} placeholder="2026" inputmode="numeric" disabled={erIGang()} />
			</Field>
			<div class="row">
				<Checkbox
					id="bakgrunnsjobb"
					checked={bakgrunnsjobb}
					onCheckedChange={(checked) => {
						bakgrunnsjobb = checked === true;
						void bakgrunnsJobbEndret();
					}}
					disabled={erIGang() || !erOnline()}
				/>
				<Label for="bakgrunnsjobb">Bakgrunnsopplasting når appen er lukket</Label>
			</div>
			<p class="hint">
				LaunchAgent kjører hvert 5. minutt og pusher uopplastede filer til
				serveren — bare når appen ikke kjører (lås mot overlapp).
				{#if erDev()}
					Dev-versjonen fjerner jobben automatisk ved stop.
				{/if}
				{#if bakgrunnsFeil}
					<span class="hint feil-tekst">{bakgrunnsFeil}</span>
				{/if}
			</p>
		</Kort>
	{:else if aktiv === 'jobber'}
		<Kort tittel="Opplastingsjobber">
			{#if lasterOppNaa()}
				<p class="indikator" role="status">
					⇧ Laster opp nå: {lasterOppNaa()!.gjenstaar} filer gjenstår
					({lasterOppNaa()!.prosent} %)
				</p>
			{/if}
			{#if delvisOpplast.length > 0}
				<ul class="opplast-liste">
					{#each delvisOpplast as s (s.prosjekt)}
						<li>
							<span>{s.prosjekt}</span>
							<span class="opplast-tall">
								⇧ {s.opplastet}/{s.total}
								({Math.round((s.opplastet * 100) / Math.max(1, s.total))} %)
							</span>
						</li>
					{/each}
				</ul>
			{:else if !lasterOppNaa()}
				<p class="hint">Alt er lastet opp.</p>
			{/if}
			{#if app.jobber.length > 0}
				<ul class="jobbeliste">
					{#each app.jobber as jobb (jobb.id)}
						<li data-status={jobb.status}>
							<span class="jobb-navn">
								{jobb.prosjekt || 'Staging'}
								<span class="jobb-kilde">{jobb.kilde === 'kamera' ? 'kamera' : jobb.kilde === 'mappe' ? 'mappe' : 'filer'}</span>
							</span>
							<span class="jobb-status">
								{#if jobb.status === 'kjoerer'}
									Kjører …
								{:else if jobb.status === 'feilet'}
									Feilet{jobb.tekst ? ` — ${jobb.tekst}` : ''}
								{:else}
									{jobb.placed} plassert · {jobb.uploaded} opplastet · {jobb.skipped} hoppet over{jobb.failed > 0 ? ` · ${jobb.failed} feilet` : ''}
								{/if}
							</span>
							<span class="jobb-tid">{new Date(jobb.startet).toLocaleTimeString('nb-NO')}</span>
						</li>
					{/each}
				</ul>
			{:else}
				<p class="hint">Ingen opplastingsjobber ennå.</p>
			{/if}
		</Kort>
		{#if bygg}
			<p class="versjonsrad">Versjon {versjon || '0.0.1'} · bygg {bygg}</p>
		{/if}
		<Kort tittel="Serverens bakgrunnsjobber">
			<div class="row">
				<Button
					class="liten"
					onclick={hentJobbko}
					disabled={!erOnline() || henterKo}
				>
					{henterKo ? 'Henter …' : 'Hent'}
				</Button>
			</div>
			{#each jobbko ?? [] as j (j.navn)}
				<div class="ko-rad">
					<span class="ko-navn">{j.navn}</span>
					<span class="ko-status" data-status={j.status}>
						{#if j.status === 'kjoerer'}Kjører{:else if j.status === 'i-ko'}I kø{:else}Tom{/if}
						{#if j.sist}
							· sist {new Date(j.sist.start * 1000).toLocaleTimeString('nb-NO')}
							({j.sist.status === 'ok' ? 'ok' : 'feil'})
						{/if}
					</span>
				</div>
			{/each}
		</Kort>
		<Kort tittel="Historikk">
			{#if app.log.length > 0}
				<ul class="jobblogg">
					{#each app.log.slice(-80).reverse() as l (l.time + l.text)}
						<li><span class="jobb-klokke">{l.time}</span> {l.text}</li>
					{/each}
				</ul>
			{:else}
				<Tomt>Ingen hendelser logget ennå.</Tomt>
			{/if}
		</Kort>
	{:else if aktiv === 'duplikater'}
		<Kort tittel="Duplikater">
			<p class="hint">
				Samme innhold (SHA-256) lagret flere steder i biblioteket — typisk
				importert før duplikatdeteksjonen kom. Les-only: appen sletter aldri.
			</p>
			<div class="row">
				<Button
					class="liten"
					onclick={hentDuplikater}
					disabled={!erOnline() || henterDuplikater}
				>
					{henterDuplikater ? 'Henter …' : 'Sjekk duplikater på serveren'}
				</Button>
				{#if duplikater !== null}
					<span class="hint">
						{duplikater.length === 0
							? 'Ingen duplikater — hvert innhold finnes bare ett sted.'
							: `${duplikater.length} gruppe${duplikater.length === 1 ? '' : 'r'}`}
					</span>
				{/if}
			</div>
			{#each duplikater ?? [] as gruppe (gruppe.hash)}
				<div class="dupgruppe">
					<span class="duphash">{gruppe.hash.slice(0, 12)}…</span>
					<ul>
						{#each gruppe.bilder as bilde (bilde.prosjekt + bilde.fil)}
							<li>
								{bilde.prosjekt}/{bilde.subfolder}/{bilde.fil}
							</li>
						{/each}
					</ul>
				</div>
			{/each}
		</Kort>
	{/if}
</InnstillingerSkall>

<style>
	.row {
		margin-block-start: 0.6rem;
		display: flex;
		gap: 0.75rem;
		align-items: center;
		flex-wrap: wrap;
	}

	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.85rem;
	}
	.samtidighet-velger {
		background: var(--ui-background);
		color: var(--ui-foreground);
		border: 1px solid var(--ui-border);
		border-radius: 8px;
		padding: 0.4rem 0.6rem;
		font-size: 0.9rem;
		width: 6rem;
	}

	.feil-tekst {
		display: block;
		color: var(--ui-destructive);
	}

	.online {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.indikator {
		margin: 0 0 0.5rem;
		padding: 0.45rem 0.6rem;
		border: 1px solid var(--ui-primary);
		border-radius: var(--ui-radius);
		background: var(--ui-muted);
		color: var(--ui-primary);
		font-weight: 600;
		font-size: 0.85rem;
	}

	.opplast-liste {
		list-style: none;
		margin: 0 0 0.75rem;
		padding: 0;
		display: grid;
		gap: 0.35rem;
		font-size: 0.85rem;
	}

	.opplast-liste li {
		display: flex;
		justify-content: space-between;
		gap: 0.75rem;
	}

	.opplast-tall {
		color: var(--ui-primary);
		font-weight: 600;
		white-space: nowrap;
	}

	.jobbeliste {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
	}

	.jobbeliste li {
		display: flex;
		flex-direction: column;
		gap: 0.1rem;
		padding: 0.45rem 0.6rem;
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
	}

	.jobbeliste li[data-status='kjoerer'] {
		border-color: var(--ui-primary);
	}

	.jobbeliste li[data-status='feilet'] {
		border-color: var(--ui-destructive);
	}

	.jobb-navn {
		font-weight: 600;
		font-size: 0.85rem;
	}

	.jobb-kilde {
		margin-inline-start: 0.4rem;
		font-size: 0.7rem;
		font-weight: 400;
		color: var(--ui-muted-foreground);
		text-transform: uppercase;
		letter-spacing: 0.05em;
	}

	.jobb-status {
		font-size: 0.78rem;
		color: var(--ui-muted-foreground);
	}

	.jobbeliste li[data-status='feilet'] .jobb-status {
		color: var(--ui-destructive);
	}

	.jobb-tid {
		font-size: 0.7rem;
		color: var(--ui-muted-foreground);
	}

	.ko-rad {
		display: flex;
		gap: 0.6rem;
		align-items: baseline;
		font-size: 0.8rem;
		margin-block-start: 0.3rem;
	}

	.ko-navn {
		font-family: var(--ui-font-mono, ui-monospace, monospace);
		min-width: 12rem;
	}

	.ko-status[data-status='kjoerer'] {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.ko-status[data-status='i-ko'] {
		color: var(--ui-muted-foreground);
	}

	.dupgruppe {
		margin-block-start: 0.6rem;
		padding: 0.5rem 0.75rem;
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
	}

	.duphash {
		font-family: var(--ui-font-mono, ui-monospace, monospace);
		font-size: 0.75rem;
		color: var(--ui-warning, #b45309);
	}

	.dupgruppe ul {
		margin: 0.25rem 0 0;
		padding-inline-start: 1rem;
		font-size: 0.85rem;
	}

	.jobblogg {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		font-size: 0.8rem;
	}

	.jobb-klokke {
		font-variant-numeric: tabular-nums;
		color: var(--ui-muted-foreground);
		margin-inline-end: 0.4rem;
	}

	:global(button.liten) {
		font-size: 0.85rem;
		padding: 0.3rem 0.8rem;
	}
	.versjonsrad {
		font-size: 0.8rem;
		color: var(--ui-muted-foreground);
		font-variant-numeric: tabular-nums;
	}
</style>
