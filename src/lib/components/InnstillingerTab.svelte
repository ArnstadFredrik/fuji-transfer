<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { Button } from '@ui-sdk/svelte/button';
	import { Checkbox } from '@ui-sdk/svelte/checkbox';
	import { Field, FieldDescription, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { Label } from '@ui-sdk/svelte/label';
	import { app, addLog, erOnline, erIGang } from '../appstate.svelte';

	let tester = $state(false);

	/** Bakgrunnsjobb-tilstand: lest fra disk (plist finnes eller ikke). */
	let bakgrunnsjobb = $state(false);
	let bakgrunnsFeil = $state('');

	$effect(() => {
		invoke<boolean>('bakgrunnsjobb_aktiv')
			.then((aktiv) => (bakgrunnsjobb = aktiv))
			.catch(() => {});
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
</script>

<div class="stack">
	<section class="kort">
		<h2>bilde-inject server</h2>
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
	</section>

	<section class="kort">
		<h2>Kamera</h2>
		<Field>
			<FieldLabel>Klientnavn (kameraet søker etter dette)</FieldLabel>
			<Input bind:value={app.clientName} placeholder="Fredriks Mac" disabled={erIGang()} />
		</Field>
	</section>

	<section class="kort">
		<h2>Bibliotek</h2>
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
	</section>

	<!-- Duplikater: samme innhold (SHA-256) lagret flere steder på serveren.
	     Les-only, som web-uiens Innstillinger → Duplikater. -->
	<section class="kort">
		<h2>Duplikater</h2>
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
		{#each duplikater ?? [] as gruppe, i (gruppe.hash)}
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
	</section>
</div>

<style>
	.kort {
		background: var(--ui-background);
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
		padding: 1rem;
	}

	.kort h2 {
		margin: 0 0 0.6rem;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--ui-muted-foreground);
	}

	.row {
		margin-block-start: 0.6rem;
	}

	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.85rem;
	}

	.feil-tekst {
		display: block;
		color: var(--ui-destructive);
	}

	.online {
		color: var(--ui-primary);
		font-weight: 600;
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

	:global(button.liten) {
		font-size: 0.85rem;
		padding: 0.3rem 0.8rem;
	}
</style>
