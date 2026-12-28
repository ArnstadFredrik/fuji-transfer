<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { getCurrentWebview } from '@tauri-apps/api/webview';
	import { FolderInputIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from '@ui-sdk/svelte/dialog';
	import { Field, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import {
		Progress,
		ProgressIndicator,
		ProgressTrack
	} from '@ui-sdk/svelte/progress';
	import { app, addLog, erIGang, erOnline } from '../appstate.svelte';

	// Monterte volum som er kjent fra før (ikke foreslå igjen)
	let kjente = $state<string[]>([]);
	// Dialog for import av droppede filer / montert volum
	let dialog = $state<{ source: string; files: string[] | null } | null>(null);
	let dialogProject = $state('');
	let dragOver = $state(false);

	async function listMounts() {
		try {
			const mounts = await invoke<string[]>('list_mounts');
			const nye = mounts.filter((m) => !kjente.includes(m));
			for (const m of mounts) {
				if (!kjente.includes(m)) kjente = [...kjente, m];
			}
			app.nyeMonterte = nye;
			for (const m of nye) {
				addLog(`Montert volum oppdaget: ${m}`);
			}
		} catch {
			// /Volumes finnes ikke på alle plattformer — stille
		}
	}

	async function importKilde(source: string, files: string[] | null) {
		if (!app.project.trim()) {
			addLog('Prosjektnavn mangler — fyll det inn i dialogen.');
			return;
		}
		app.phase = 'downloading';
		app.currentFiles = [];
		app.errorText = '';
		try {
			if (files) {
				await invoke('import_files', {
					files,
					dir: app.dir,
					project: app.project.trim(),
					year: app.yearText.trim() ? Number(app.yearText.trim()) : null,
					clientName: app.clientName || null,
					injectUrl: app.injectUrl || null
				});
			} else {
				await invoke('import_folder', {
					sourceDir: source,
					dir: app.dir,
					project: app.project.trim(),
					year: app.yearText.trim() ? Number(app.yearText.trim()) : null,
					clientName: app.clientName || null,
					injectUrl: app.injectUrl || null
				});
			}
			// Håndtert — ikke foreslå samme volum igjen
			app.nyeMonterte = app.nyeMonterte.filter((m) => m !== source);
			dialog = null;
		} catch (e) {
			app.phase = 'failed';
			app.errorText = String(e);
			addLog(`Feil: ${app.errorText}`);
		}
	}

	function aapneDialog(source: string, files: string[] | null) {
		dialog = { source, files };
		dialogProject = app.project;
	}

	async function startCamera() {
		app.errorText = '';
		if (!app.project.trim()) {
			app.errorText = 'Prosjektnavn mangler.';
			return;
		}
		app.phase = 'waiting';
		app.currentFiles = [];
		app.statusText = 'Venter på kameraet …';
		try {
			await invoke('start_sync', {
				dir: app.dir,
				project: app.project.trim(),
				year: app.yearText.trim() ? Number(app.yearText.trim()) : null,
				clientName: app.clientName || null,
				injectUrl: app.injectUrl || null
			});
		} catch (e) {
			app.phase = 'failed';
			app.errorText = String(e);
			addLog(`Feil: ${app.errorText}`);
		}
	}

	async function cancel() {
		await invoke('cancel_sync');
		addLog('Avbryter …');
	}

	/** Samlet fremdrift for filene som lastes nå. */
	const fremdrift = $derived.by(() => {
		const aktive = app.currentFiles.filter((f) => f.state === 'downloading');
		if (aktive.length === 0) return null;
		const done = aktive.reduce((a, f) => a + Math.min(f.done, f.total), 0);
		const total = aktive.reduce((a, f) => a + f.total, 0);
		return total > 0 ? Math.round((done / total) * 100) : 0;
	});

	// Tauri drag & drop — filer/mapper droppet på import-fanen
	$effect(() => {
		const unlisten = getCurrentWebview().onDragDropEvent((ev) => {
			if (ev.payload.type === 'over') {
				dragOver = true;
			} else if (ev.payload.type === 'leave') {
				dragOver = false;
			} else if (ev.payload.type === 'drop') {
				dragOver = false;
				const paths = ev.payload.paths;
				if (paths.length === 0) return;
				if (paths.length === 1) {
					const p = paths[0];
					const erMappe = !/\.[a-z0-9]+$/i.test(p.split('/').pop() ?? '');
					aapneDialog(p, erMappe ? null : [p]);
				} else {
					aapneDialog(paths[0], paths);
				}
			}
		});
		return () => {
			unlisten.then((u) => u());
		};
	});

	$effect(() => {
		const id = setInterval(listMounts, 4000);
		return () => clearInterval(id);
	});
</script>

<div class="stack">
	<!-- Import-dialog: nytt prosjektnavn eller velg eksisterende -->
	{#if dialog}
		<Dialog open>
			<DialogBackdrop />
			<DialogContent class="dialog">
				<DialogTitle>Importer til prosjekt</DialogTitle>
				<p data-slot="hint">
					Kilde: {dialog.files ? `${dialog.files.length} filer` : dialog.source}
				</p>
				<Field>
					<FieldLabel>Prosjektnavn</FieldLabel>
					<Input bind:value={dialogProject} placeholder="F.eks. Ferie 2026" autocomplete="off" />
				</Field>
				{#if app.serverProjects.length > 0}
					<p data-slot="hint">Eksisterende på serveren:</p>
					<div class="eksisterende">
						{#each app.serverProjects.slice(0, 12) as sp (sp.year + sp.name)}
							<Button
								class="eksisterende-lenke {dialogProject === sp.name ? 'valgt' : ''}"
								onclick={() => (dialogProject = sp.name)}
							>
								{sp.year}/{sp.name}
							</Button>
						{/each}
					</div>
				{/if}
				<div class="row">
					<Button
						data-variant="solid"
						disabled={!dialogProject.trim() || erIGang()}
						onclick={() => {
							if (!dialog) return;
							app.project = dialogProject.trim();
							importKilde(dialog.source, dialog.files);
						}}
					>
						Importer
					</Button>
					<Button onclick={() => (dialog = null)}>Avbryt</Button>
				</div>
			</DialogContent>
		</Dialog>
	{/if}

	<!-- Nytt montert volum-forslag -->
	{#if !erIGang() && app.nyeMonterte.length > 0 && !dialog}
		<section class="kort" data-variant="forslag">
			{#each app.nyeMonterte as m (m)}
				<div class="forslags-rad">
					<span><strong>{m}</strong> er montert</span>
					<Button class="liten" onclick={() => aapneDialog(m, null)}>Importer …</Button>
					<Button
						class="liten"
						onclick={() => {
							app.nyeMonterte = app.nyeMonterte.filter((x) => x !== m);
						}}
					>
						Hopp over
					</Button>
				</div>
			{/each}
		</section>
	{/if}

	<!-- Dropzone -->
	<Button
		class="dropzone"
		data-slot="file-input-dropzone"
		data-drag-over={dragOver ? '' : undefined}
		disabled={erIGang()}
		onclick={() => aapneDialog(app.dir, null)}
	>
		<FolderInputIcon class="ikon" aria-hidden="true" />
		{#if erIGang()}
			<p>En jobb kjører …</p>
		{:else}
			<p><strong>Dropp bilder her</strong> — eller klikk for å velge kilde</p>
			<p data-slot="hint">Minnekort, USB-kamera eller mapper fra Mac-en</p>
		{/if}
	</Button>

	<!-- Kamera -->
	<section class="kort">
		<p class="status {app.phase === 'failed' ? 'feil' : ''}">{app.statusText}</p>
		<div class="row">
			{#if !erIGang()}
				<Button data-variant="solid" onclick={startCamera} disabled={!app.dir}>
					Synkroniser fra kamera
				</Button>
			{:else}
				<Button data-variant="destructive" onclick={cancel}>Avbryt</Button>
			{/if}
			<span data-slot="hint">{app.cameraName || 'Fujifilm X-T1'} · PC AutoSave</span>
			{#if !erOnline()}
				<span data-slot="hint">offline — lagres bare lokalt</span>
			{:else}
				<span data-slot="hint" class="online">online</span>
			{/if}
		</div>
		{#if fremdrift !== null}
			<Progress value={fremdrift} max={100} aria-label="Nedlastingsfremdrift">
				<ProgressTrack>
					<ProgressIndicator />
				</ProgressTrack>
			</Progress>
		{/if}
		{#if app.errorText}
			<p class="feiltekst">{app.errorText}</p>
		{/if}
	</section>

	<!-- Filer i gang -->
	{#if app.currentFiles.length > 0}
		<section class="kort">
			<h2>Filer</h2>
			<ul data-slot="file-input-list">
				{#each app.currentFiles as f (f.name)}
					<li data-slot="file-input-item">
						<span class="filnavn">{f.name}</span>
						{#if f.state === 'skipped'}
							<span class="status-merke">finnes fra før</span>
						{:else if f.state === 'done'}
							<span class="status-merke ok">ferdig</span>
						{:else}
							<span class="status-merke">{Math.round((f.done * 100) / (f.total || 1))}%</span>
						{/if}
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	<!-- Logg -->
	{#if app.log.length > 0}
		<section class="kort">
			<h2>Logg</h2>
			<ul class="logg">
				{#each app.log as l}
					<li><span class="klokke">{l.time}</span> {l.text}</li>
				{/each}
			</ul>
		</section>
	{/if}
</div>

<style>
	:global(.dialog) {
		width: min(34rem, 92vw);
		max-height: 80vh;
		overflow-y: auto;
	}

	.kort {
		background: var(--ui-background);
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
		padding: 1rem;
	}

	.kort[data-variant='forslag'] {
		border-color: var(--ui-primary);
	}

	.kort h2 {
		margin: 0 0 0.6rem;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--ui-muted-foreground);
	}

	.forslags-rad {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		font-size: 0.9rem;
		flex-wrap: wrap;
	}

	.forslags-rad span {
		flex: 1;
		min-width: 8rem;
		word-break: break-all;
	}

	.eksisterende {
		display: flex;
		flex-wrap: wrap;
		gap: 0.4rem;
		margin-block-end: 0.6rem;
	}

	:global(button.eksisterende-lenke.valgt) {
		border-color: var(--ui-primary);
		color: var(--ui-primary);
	}

	:global(button.dropzone) {
		width: 100%;
		color: var(--ui-foreground);
		font-weight: 400;
	}

	:global(button.dropzone .ikon) {
		width: 1.4rem;
		height: 1.4rem;
	}

	:global(button.dropzone p) {
		margin: 0.15rem 0;
	}

	.status {
		margin: 0 0 0.6rem;
		font-weight: 500;
	}

	.status.feil {
		color: var(--ui-destructive);
	}

	.feiltekst {
		margin: 0.6rem 0 0;
		color: var(--ui-destructive);
		font-size: 0.9rem;
	}

	.status-merke {
		font-size: 0.75rem;
		color: var(--ui-muted-foreground);
	}

	.status-merke.ok {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.online {
		color: var(--ui-primary);
		font-weight: 600;
	}

	.filnavn {
		flex: 1;
		font-family: var(--ui-font-mono, ui-monospace, monospace);
		font-size: 0.85rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}

	.logg {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 14rem;
		overflow-y: auto;
		font-size: 0.8rem;
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
	}

	.klokke {
		color: var(--ui-muted-foreground);
		font-variant-numeric: tabular-nums;
	}
</style>
