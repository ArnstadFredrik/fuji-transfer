<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { listen, type UnlistenFn } from '@tauri-apps/api/event';
	import {
		app,
		addLog,
		loggPersist,
		startJobb,
		avsluttJobb,
		erOnline,
		type SyncEvent
	} from '#lib/appstate.svelte';
	import ImportTab from '#lib/components/ImportTab.svelte';
	import ProsjekterTab from '#lib/components/ProsjekterTab.svelte';
	import ProsjektDetalj from '#lib/components/ProsjektDetalj.svelte';
	import InnstillingerTab from '#lib/components/InnstillingerTab.svelte';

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
				app.kameraTotal = ev.count ?? null;
				app.currentFiles = []; // fersk k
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
					f.name === ev.file
						? { ...f, state: 'importert', done: f.total, sti: ev.sti ?? f.sti }
						: f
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
				// Mappe/SD-import: hver plassert fil vises i draweren med sti
				// (thumbnailen hentes fra preview-protokollen). Upsert på navn
				// eller sti — kamerakilden gir både download-done og dette.
				const navn = ev.file ?? '?';
				const sti = ev.sti ?? undefined;
				app.currentFiles = [
					...app.currentFiles.filter((f) => f.name !== navn && f.sti !== sti),
					{ name: navn, done: 1, total: 1, state: 'importert', sti }
				];
				addLog(`${ev.file} → ${ev.year}/${ev.project ?? ''}/${ev.mappe ?? ''}/`);
				break;
			case 'staging':
				app.staging = {
					path: ev.text ?? '',
					year: ev.year ?? new Date().getFullYear(),
					files: ev.count ?? 0
				};
				addLog(`${ev.count ?? 0} filer venter på prosjektvalg (staging).`);
				break;
			case 'hashing':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file && f.state !== 'ferdig'
						? { ...f, state: 'hasher' }
						: f
				);
				break;
			case 'upload-started':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file && f.state !== 'ferdig'
						? { ...f, state: 'laster-opp', done: 0, total: ev.total ?? f.total }
						: f
				);
				app.statusText = `Laster opp ${ev.file} …`;
				break;
			case 'upload-progress':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file && f.state === 'laster-opp'
						? { ...f, done: ev.done ?? 0, total: ev.total ?? f.total }
						: f
				);
				break;
			case 'uploaded':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file ? { ...f, state: 'ferdig', done: f.total } : f
				);
				addLog(`Pushet ${ev.file} til bilde-inject.`);
				break;
			case 'upload-failed':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file
						? { ...f, state: 'feilet', årsak: ev.reason ?? undefined }
						: f
				);
				addLog(`Push feilet for ${ev.file}: ${ev.reason ?? '?'}`);
				break;
			case 'upload-skipped':
				app.currentFiles = app.currentFiles.map((f) =>
					f.name === ev.file
						? { ...f, state: 'skipped', årsak: ev.reason ?? undefined }
						: f
				);
				addLog(`${ev.file}: ${ev.reason ?? 'finnes fra før på serveren'} — hoppet over.`);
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
				avsluttJobb('ferdig', {
					placed: ev.count ?? 0,
					skipped: Math.round(ev.total ?? 0),
					uploaded: Math.round(ev.done ?? 0),
					failed: ev.year ?? 0
				});
				app.phase = 'done';
				app.statusText = `Ferdig: ${ev.count ?? 0} plassert, ${ev.total ?? 0} hoppet over, ${ev.done ?? 0} pushet, ${ev.year ?? 0} feilet.`;
				addLog(app.statusText);
				break;
		}
	}

	async function refreshProjects() {
		if (!app.dir) {
			loggPersist('refreshProjects: app.dir tom — avbryter');
			return;
		}
		try {
			app.projects = await invoke('list_projects', { dir: app.dir });
			loggPersist(`refreshProjects: ${JSON.stringify(app.projects)}`);
		} catch (e) {
			loggPersist(`refreshProjects FEIL: ${e}`);
			addLog(`Kunne ikke liste prosjekter: ${e}`);
		}
	}

	// DIAGNOSE (midlertidig): auto-pne testbilder ved oppstart
	$effect(() => {
		loggPersist(`auto-pne-effekt: detalj=${app.detalj?.name ?? 'null'} projekter=${app.projects.length}`);
		if (app.projects.length > 0 && !(window as any).__autoSlettKjort) {
			const tb = app.projects.find((p) => p.name === 'testbilder');
			if (tb) {
				(window as any).__autoSlettKjort = true;
				if (!app.detalj) {
					app.detalj = { year: 2026, name: 'testbilder', onServer: true };
				}
				loggPersist('auto-pnet testbilder');
				// DIAGNOSE: auto-slett lokal kopi etter 3 s (reproduserer flyten)
				setTimeout(() => {
					loggPersist('AUTO-SLETT: starter slett_lokal_kopi');
					invoke<{ slettet: boolean; antall?: number; mismatch?: number; rapport?: string }>(
						'slett_lokal_kopi',
						{ dir: app.dir, year: 2026, project: 'testbilder' }
					)
						.then((r) => {
							loggPersist(`AUTO-SLETT ferdig: ${JSON.stringify(r)}`);
						})
						.catch((e) => {
							loggPersist(`AUTO-SLETT FEIL: ${e instanceof Error ? e.stack ?? e.message : String(e)}`);
						});
				}, 3000);
			}
		}
	});

	async function loadServerTree() {
		if (!app.dir) return;
		// Online: hent live frst (cacher i katalogen), les s fra db
		if (erOnline()) {
			await invoke('refresh_tree', { dir: app.dir, injectUrl: app.injectUrl }).catch(() => {});
		}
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

	// Init + persistens + periodisk oppdatering av prosjektliste.
	// Innstillingene bor naa i ~/.fuji-transfer/innstillinger.json (Rust-lesbar:
	// LaunchAgenten leser biblioteksrot/server-URL direkte, ingen innbakt kopi).
	$effect(() => {
		invoke<{
			dir?: string;
			injectUrl?: string;
			prosjekt?: string;
			clientName?: string;
			yearText?: string;
			samtidighet?: number;
		}>('les_innstillinger').then((i) => {
			// Engangs-migrering fra localStorage: filen opprettet før skiftet
			// er tom — hent de gamle verdiene (hvis de finnes) og skriv dem inn.
			const tom = !i.dir && !i.injectUrl;
			if (tom && localStorage.getItem('ft-dir')) {
				i.dir = localStorage.getItem('ft-dir') ?? '';
				i.injectUrl = localStorage.getItem('ft-inject-url') ?? '';
				i.prosjekt = localStorage.getItem('ft-project') ?? undefined;
				i.clientName = localStorage.getItem('ft-client-name') ?? undefined;
				i.yearText = localStorage.getItem('ft-year') ?? undefined;
			}
			app.dir = i.dir ?? '';
			app.injectUrl = i.injectUrl ?? '';
			app.project = i.prosjekt ?? `X-T1 ${new Date().toISOString().slice(0, 10)}`;
			app.clientName = i.clientName ?? app.clientName;
			app.yearText = i.yearText ?? '';
			app.opplastingsSamtidighet = Math.min(5, Math.max(1, i.samtidighet ?? 3));
			loggPersist(`innstillinger lest: dir=${app.dir} url=${app.injectUrl}`);
			if (!app.dir) {
				invoke<string>('default_dir').then((d) => {
					if (!app.dir) app.dir = d;
				});
			}
			refreshAll();
		});
		const refreshId = setInterval(refreshProjects, 60_000);
		return () => {
			clearInterval(refreshId);
		};
	});

	// Lagre innstillingene (debounced) naar de endres
	$effect(() => {
		const verdier = {
			dir: app.dir,
			injectUrl: app.injectUrl,
			prosjekt: app.project,
			clientName: app.clientName,
			yearText: app.yearText,
			samtidighet: app.opplastingsSamtidighet
		};
		const t = setTimeout(() => {
			void invoke('skriv_innstillinger', { data: verdier });
		}, 800);
		return () => clearTimeout(t);
	});
</script>

{#if app.detalj}
	<ProsjektDetalj />
{:else if app.tab === 'import'}
	<ImportTab />
{:else if app.tab === 'prosjekter'}
	<ProsjekterTab />
{:else}
	<InnstillingerTab />
{/if}
