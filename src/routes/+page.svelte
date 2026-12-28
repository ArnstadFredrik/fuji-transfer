<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { listen, type UnlistenFn } from '@tauri-apps/api/event';
	import { app, addLog, type SyncEvent } from '../lib/appstate.svelte';
	import ImportTab from '../lib/components/ImportTab.svelte';
	import ProsjekterTab from '../lib/components/ProsjekterTab.svelte';
	import ProsjektDetalj from '../lib/components/ProsjektDetalj.svelte';
	import InnstillingerTab from '../lib/components/InnstillingerTab.svelte';

	function onEvent(ev: SyncEvent) {
		switch (ev.type) {
			case 'waiting':
				app.phase = 'waiting';
				app.statusText = 'Venter på kameraet (PC AutoSave) …';
				addLog('Venter på kamera — velg PC AUTO SAVE på kameraet.');
				break;
			case 'registered':
				app.phase = 'registered';
				app.statusText = 'Kameraet er registrert — velg overføring på kameraet …';
				addLog('Registrert — bekreft overføring på kameraet.');
				break;
			case 'connected':
				app.phase = 'connected';
				app.cameraName = ev.camera ?? 'kamera';
				app.statusText = `Koblet til ${app.cameraName}`;
				addLog(`Koblet til ${app.cameraName}.`);
				break;
			case 'listing':
				app.statusText = `Lister kortet (${ev.count ?? 0} objekter) …`;
				break;
			case 'download-started':
				app.phase = 'downloading';
				app.currentFiles = [
					...app.currentFiles,
					{ name: ev.file ?? '?', done: 0, total: ev.total ?? 0, state: 'downloading' }
				];
				app.statusText = `Laster ned ${ev.file} …`;
				break;
			case 'download-progress':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file && f.state === 'downloading'
						? { ...f, done: ev.done ?? 0, total: ev.total ?? f.total }
						: f
				);
				break;
			case 'download-done':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file ? { ...f, state: 'done', done: f.total } : f
				);
				addLog(`Lastet ned ${ev.file}.`);
				break;
			case 'skipped':
				app.currentFiles = [
					...app.currentFiles,
					{ name: ev.file ?? '?', done: 0, total: 0, state: 'skipped' }
				];
				addLog(`${ev.file} finnes fra før — hoppet over.`);
				break;
			case 'local-file-placed':
				addLog(`${ev.file} → ${ev.year}/${ev.project ?? ''}/${ev.mappe ?? ''}/`);
				break;
			case 'uploaded':
				addLog(`Pushet ${ev.file} til bilde-inject.`);
				break;
			case 'upload-failed':
				addLog(`Push feilet for ${ev.file}: ${ev.reason ?? '?'}`);
				break;
			case 'tree-updated':
				addLog(`Server-tre oppdatert (${ev.count ?? 0} prosjekter).`);
				break;
			case 'import-started':
				app.phase = 'downloading';
				addLog(`Importerer ${ev.count ?? 0} filer fra ${ev.text ?? 'kilde'} …`);
				break;
			case 'message':
				if (ev.text) {
					app.statusText = ev.text;
					addLog(ev.text);
				}
				break;
			case 'done':
				app.phase = 'done';
				app.statusText = `Ferdig: ${ev.count ?? 0} plassert, ${ev.total ?? 0} hoppet over, ${ev.done ?? 0} pushet, ${ev.year ?? 0} feilet.`;
				addLog(app.statusText);
				break;
		}
	}

	async function refreshProjects() {
		if (!app.dir) return;
		try {
			app.projects = await invoke('list_projects', { dir: app.dir });
		} catch (e) {
			addLog(`Kunne ikke liste prosjekter: ${e}`);
		}
	}

	async function loadServerTree() {
		if (!app.dir) return;
		try {
			const tree = await invoke<{
				fetchedAt: number;
				projects: { year: number; name: string; imageCount: number | null }[];
			} | null>('get_server_tree', { dir: app.dir });
			app.serverProjects = tree?.projects ?? [];
			app.treeFetchedAt = tree?.fetchedAt ?? null;
		} catch {
			// state.json finnes kanskje ikke ennå — stille
		}
	}

	async function refreshAll() {
		await Promise.all([refreshProjects(), loadServerTree()]);
	}

	$effect(() => {
		const unsubs: Promise<UnlistenFn>[] = [
			listen<SyncEvent>('sync-event', (e) => onEvent(e.payload)),
			listen<{
				placed: number;
				skipped: number;
				uploaded: number;
				failed: number;
				project?: string;
			}>('sync-finished', (e) => {
				app.phase = 'done';
				app.statusText = `Ferdig: ${e.payload.placed} plassert, ${e.payload.skipped} hoppet over, ${e.payload.uploaded} pushet, ${e.payload.failed} feilet.`;
				addLog(app.statusText);
				refreshAll();
			}),
			listen<{ cancelled: boolean; error: string }>('sync-failed', (e) => {
				app.phase = e.payload.cancelled ? 'idle' : 'failed';
				app.statusText = e.payload.cancelled ? 'Avbrutt.' : `Feil: ${e.payload.error}`;
				app.errorText = e.payload.cancelled ? '' : e.payload.error;
				addLog(app.statusText);
			})
		];
		return () => {
			unsubs.forEach(async (u) => (await u)());
		};
	});

	// Init + persistens + periodisk oppdatering av prosjektliste
	$effect(() => {
		app.dir = localStorage.getItem('ft-dir') ?? '';
		app.injectUrl = localStorage.getItem('ft-inject-url') ?? '';
		app.project =
			localStorage.getItem('ft-project') ?? `X-T1 ${new Date().toISOString().slice(0, 10)}`;
		app.clientName = localStorage.getItem('ft-client-name') ?? app.clientName;
		app.yearText = localStorage.getItem('ft-year') ?? '';
		invoke<string>('default_dir').then((d) => {
			if (!app.dir) app.dir = d;
		});
		refreshAll();
		const save = () => {
			localStorage.setItem('ft-dir', app.dir);
			localStorage.setItem('ft-inject-url', app.injectUrl);
			localStorage.setItem('ft-project', app.project);
			localStorage.setItem('ft-client-name', app.clientName);
			localStorage.setItem('ft-year', app.yearText);
		};
		const saveId = setInterval(save, 2000);
		const refreshId = setInterval(refreshProjects, 60_000);
		return () => {
			clearInterval(saveId);
			clearInterval(refreshId);
		};
	});
</script>

<header>
	<h1>Fuji Transfer</h1>
	{#if app.detalj}
		<nav class="faner">
			<button class="fane" onclick={() => (app.detalj = null)}>← Prosjekter</button>
		</nav>
	{:else}
		<nav class="faner">
			<button
				class="fane"
				class:aktiv={app.tab === 'import'}
				onclick={() => (app.tab = 'import')}
			>
				Import
			</button>
			<button
				class="fane"
				class:aktiv={app.tab === 'prosjekter'}
				onclick={() => (app.tab = 'prosjekter')}
			>
				Prosjekter
			</button>
			<button
				class="fane"
				class:aktiv={app.tab === 'innstillinger'}
				onclick={() => (app.tab = 'innstillinger')}
			>
				Innstillinger
			</button>
		</nav>
	{/if}
</header>

{#if app.detalj}
	<ProsjektDetalj />
{:else if app.tab === 'import'}
	<ImportTab />
{:else if app.tab === 'prosjekter'}
	<ProsjekterTab />
{:else}
	<InnstillingerTab />
{/if}

<style>
	header {
		display: flex;
		align-items: center;
		gap: 24px;
		margin-bottom: 18px;
		flex-wrap: wrap;
	}
	header h1 {
		margin: 0;
		font-size: 1.4rem;
		letter-spacing: -0.02em;
	}
	.faner {
		display: flex;
		gap: 4px;
	}
	.fane {
		background: none;
		border: none;
		color: var(--muted, #888);
		padding: 8px 16px;
		font-size: 0.95rem;
		font-weight: 500;
		border-radius: 8px;
		cursor: pointer;
	}
	.fane.aktiv {
		background: var(--card, rgba(128, 128, 128, 0.12));
		color: inherit;
	}
	:global(body) {
		margin: 0;
		font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif;
	}
	:global(#app) {
		max-width: 900px;
		margin: 0 auto;
		padding: 20px 24px 48px;
	}
	:global(.card) {
		background: var(--card, rgba(128, 128, 128, 0.08));
		border: 1px solid var(--border, rgba(128, 128, 128, 0.2));
		border-radius: 12px;
		padding: 16px;
	}
	:global(input) {
		background: transparent;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		border-radius: 8px;
		padding: 8px 10px;
		color: inherit;
		font: inherit;
	}
	:global(input:focus) {
		outline: none;
		border-color: #34c759;
	}
</style>
