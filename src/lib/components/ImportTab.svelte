<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { getCurrentWebview } from '@tauri-apps/api/webview';
	import {
		app,
		addLog,
		erIGang,
		erOnline,
		fmtSize,
		type SyncEvent
	} from '../appstate.svelte';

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

<main>
	<!-- Import-dialog: nytt prosjektnavn eller velg eksisterende -->
	{#if dialog}
		<div class="dialog-backdrop">
			<div class="dialog card">
				<h2>Importer til prosjekt</h2>
				<p class="hint">
					Kilde: {dialog.files ? `${dialog.files.length} filer` : dialog.source}
				</p>
				<label>
					<span>Prosjektnavn</span>
					<input bind:value={dialogProject} placeholder="F.eks. Ferie 2026" />
				</label>
				{#if app.serverProjects.length > 0}
					<p class="hint">Eksisterende på serveren:</p>
					<div class="eksisterende">
						{#each app.serverProjects.slice(0, 12) as sp (sp.year + sp.name)}
							<button
								class="small"
								class:valgt={dialogProject === sp.name}
								onclick={() => (dialogProject = sp.name)}
							>
								{sp.year}/{sp.name}
							</button>
						{/each}
					</div>
				{/if}
				<div class="controls">
					<button
						class="primary"
						disabled={!dialogProject.trim() || erIGang()}
						onclick={() => {
							if (!dialog) return;
							app.project = dialogProject.trim();
							importKilde(dialog.source, dialog.files);
						}}
					>
						Importer
					</button>
					<button class="secondary" onclick={() => (dialog = null)}>Avbryt</button>
				</div>
			</div>
		</div>
	{/if}

	<!-- Nytt montert volum-forslag -->
	{#if !erIGang() && app.nyeMonterte.length > 0 && !dialog}
		<section class="card suggest">
			{#each app.nyeMonterte as m (m)}
				<div class="suggest-row">
					<span>📦 Montert: <strong>{m}</strong></span>
					<button class="small" onclick={() => aapneDialog(m, null)}>Importer …</button>
					<button
						class="small"
						onclick={() => {
							app.nyeMonterte = app.nyeMonterte.filter((x) => x !== m);
						}}
					>
						Hopp over
					</button>
				</div>
			{/each}
		</section>
	{/if}

	<!-- Dropzone -->
	<section
		class="card dropzone"
		class:dragover={dragOver}
		role="button"
		tabindex="0"
		onclick={() => aapneDialog(app.dir, null)}
		onkeydown={(e) => e.key === 'Enter' && aapneDialog(app.dir, null)}
	>
		{#if erIGang()}
			<p>En jobb kjører …</p>
		{:else}
			<p><strong>Dropp bilder her</strong> — eller klikk for å velge kilde</p>
			<p class="hint">Minnekort, USB-kamera eller mapper fra Mac-en</p>
		{/if}
	</section>

	<!-- Kamera -->
	<section class="card">
		<div class="status-row">
			<span class="dot" class:live={erIGang()} class:error={app.phase === 'failed'}></span>
			<span class="status">{app.statusText}</span>
		</div>
		<div class="controls">
			{#if !erIGang()}
				<button class="primary" onclick={startCamera} disabled={!app.dir}>
					Synkroniser fra kamera
				</button>
			{:else}
				<button class="danger" onclick={cancel}>Avbryt</button>
			{/if}
			<span class="hint">{app.cameraName || 'Fujifilm X-T1'} · PC AutoSave</span>
			{#if !erOnline()}
				<span class="hint">offline — lagres bare lokalt</span>
			{:else}
				<span class="hint onlinetag">online</span>
			{/if}
		</div>
		{#if app.errorText}
			<p class="error">{app.errorText}</p>
		{/if}
	</section>

	<!-- Filer i gang -->
	{#if app.currentFiles.length > 0}
		<section class="card">
			<h2>Filer</h2>
			<ul class="files">
				{#each app.currentFiles as f (f.name)}
					<li>
						<span class="fname">{f.name}</span>
						{#if f.state === 'skipped'}
							<span class="tag">finnes fra før</span>
						{:else if f.state === 'done'}
							<span class="tag done">ferdig</span>
						{:else}
							<span class="tag">{Math.round((f.done * 100) / (f.total || 1))}%</span>
						{/if}
						<span class="fsize">{fmtSize(f.total)}</span>
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	<!-- Logg -->
	{#if app.log.length > 0}
		<section class="card">
			<h2>Logg</h2>
			<ul class="log">
				{#each app.log as l}
					<li><span class="time">{l.time}</span> {l.text}</li>
				{/each}
			</ul>
		</section>
	{/if}
</main>

<style>
	main {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	.dropzone {
		border: 2px dashed var(--border, rgba(128, 128, 128, 0.4));
		border-radius: 12px;
		text-align: center;
		cursor: pointer;
		padding: 32px 16px;
		transition:
			border-color 0.15s,
			background 0.15s;
	}
	.dropzone p {
		margin: 4px 0;
	}
	.dropzone.dragover {
		border-color: #34c759;
		background: rgba(52, 199, 89, 0.08);
	}
	.suggest {
		border-color: #34c759;
	}
	.suggest-row {
		display: flex;
		align-items: center;
		gap: 10px;
		font-size: 0.9rem;
	}
	.suggest-row span {
		flex: 1;
	}
	.dialog-backdrop {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.45);
		display: grid;
		place-items: center;
		z-index: 50;
	}
	.dialog {
		width: min(520px, 90vw);
		max-height: 80vh;
		overflow-y: auto;
	}
	.eksisterende {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		margin-bottom: 10px;
	}
	.eksisterende .small.valgt {
		border-color: #34c759;
		color: #34c759;
	}
	.status-row {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.dot {
		width: 10px;
		height: 10px;
		border-radius: 50%;
		background: #999;
		flex: none;
	}
	.dot.live {
		background: #34c759;
		animation: pulse 1.5s ease-in-out infinite;
	}
	.dot.error {
		background: #ff453a;
	}
	@keyframes pulse {
		50% {
			opacity: 0.4;
		}
	}
	.status {
		flex: 1;
		font-weight: 500;
	}
	.controls {
		display: flex;
		gap: 12px;
		align-items: center;
		margin-top: 12px;
		flex-wrap: wrap;
	}
	button {
		border: none;
		border-radius: 8px;
		padding: 10px 22px;
		font-size: 0.95rem;
		font-weight: 600;
		cursor: pointer;
	}
	button.primary {
		background: #34c759;
		color: #fff;
	}
	button.danger {
		background: #ff453a;
		color: #fff;
	}
	button.secondary {
		background: var(--card, rgba(128, 128, 128, 0.1));
		color: inherit;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		font-weight: 500;
	}
	button.small {
		padding: 4px 12px;
		font-size: 0.8rem;
		background: var(--card, rgba(128, 128, 128, 0.1));
		color: inherit;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		font-weight: 400;
	}
	.hint {
		color: var(--muted, #888);
		font-size: 0.85rem;
	}
	.onlinetag {
		color: #34c759;
		font-weight: 600;
	}
	.error {
		margin: 10px 0 0;
		color: #ff453a;
		font-size: 0.9rem;
	}
	.card h2 {
		margin: 0 0 10px;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--muted, #888);
	}
	.files {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 6px;
	}
	.files li {
		display: flex;
		align-items: center;
		gap: 10px;
		font-size: 0.9rem;
	}
	.fname {
		flex: 1;
		font-family: ui-monospace, monospace;
		font-size: 0.85rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tag {
		font-size: 0.75rem;
		color: var(--muted, #888);
	}
	.tag.done {
		color: #34c759;
	}
	.fsize {
		font-variant-numeric: tabular-nums;
		color: var(--muted, #888);
		font-size: 0.8rem;
	}
	.log {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 220px;
		overflow-y: auto;
		font-size: 0.8rem;
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	.time {
		color: var(--muted, #888);
		font-variant-numeric: tabular-nums;
	}
</style>
