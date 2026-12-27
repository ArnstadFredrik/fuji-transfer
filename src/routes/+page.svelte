<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { listen, type UnlistenFn } from '@tauri-apps/api/event';

	type Phase =
		| 'idle'
		| 'waiting'
		| 'registered'
		| 'connected'
		| 'downloading'
		| 'pushing'
		| 'done'
		| 'failed';

	type FileProgress = {
		name: string;
		done: number;
		total: number;
		state: 'downloading' | 'done' | 'skipped';
	};

	type SyncEvent = {
		type: string;
		camera?: string;
		file?: string;
		done?: number;
		total?: number;
		count?: number;
		year?: number;
		mappe?: string;
		project?: string;
		reason?: string;
		text?: string;
	};

	let dir = $state('');
	let clientName = $state('Fredriks Mac');
	let injectUrl = $state('');
	let project = $state('');
	let yearText = $state('');
	let sourceDir = $state('');

	let phase = $state<Phase>('idle');
	let statusText = $state('Klar.');
	let cameraName = $state('');
	let currentFiles = $state<FileProgress[]>([]);
	let log = $state<{ time: string; text: string }[]>([]);
	let errorText = $state('');
	let projects = $state<
		{
			year: number;
			name: string;
			files: number;
			bytes: number;
			uploaded: number;
			uploadedAt: number | null;
			onServer: boolean;
		}[]
	>([]);
	let serverProjects = $state<{ year: number; name: string; imageCount: number | null }[]>([]);
	let treeFetchedAt = $state<number | null>(null);

	const online = $derived(injectUrl.trim().length > 0);

	const running = $derived(phase !== 'idle' && phase !== 'done' && phase !== 'failed');
	const overall = $derived.by(() => {
		const active = currentFiles.filter((f) => f.state !== 'skipped');
		if (active.length === 0) return null;
		const done = active.reduce((a, f) => a + Math.min(f.done, f.total), 0);
		const total = active.reduce((a, f) => a + f.total, 0);
		return total > 0 ? Math.round((done / total) * 100) : 0;
	});

	function addLog(text: string) {
		const time = new Date().toLocaleTimeString('nb-NO', {
			hour: '2-digit',
			minute: '2-digit',
			second: '2-digit'
		});
		log = [...log.slice(-200), { time, text }];
	}

	function onEvent(ev: SyncEvent) {
		switch (ev.type) {
			case 'waiting':
				phase = 'waiting';
				statusText = 'Venter på kameraet (PC AutoSave) …';
				addLog('Venter på kamera — velg PC AUTO SAVE på kameraet.');
				break;
			case 'registered':
				phase = 'registered';
				statusText = 'Kameraet er registrert — velg overføring på kameraet …';
				addLog('Registrert — bekreft overføring på kameraet.');
				break;
			case 'connected':
				phase = 'connected';
				cameraName = ev.camera ?? 'kamera';
				statusText = `Koblet til ${cameraName}`;
				addLog(`Koblet til ${cameraName}.`);
				break;
			case 'listing':
				statusText = `Lister kortet (${ev.count ?? 0} objekter) …`;
				break;
			case 'download-started': {
				phase = 'downloading';
				currentFiles = [
					...currentFiles,
					{ name: ev.file ?? '?', done: 0, total: ev.total ?? 0, state: 'downloading' }
				];
				statusText = `Laster ned ${ev.file} …`;
				break;
			}
			case 'download-progress': {
				currentFiles = currentFiles.map((f) =>
					f.name === ev.file && f.state === 'downloading'
						? { ...f, done: ev.done ?? 0, total: ev.total ?? f.total }
						: f
				);
				break;
			}
			case 'download-done':
				currentFiles = currentFiles.map((f) =>
					f.name === ev.file ? { ...f, state: 'done', done: f.total } : f
				);
				addLog(`Lastet ned ${ev.file}.`);
				break;
			case 'skipped':
			currentFiles = [
				...currentFiles,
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
			phase = 'downloading';
			addLog(`Importerer ${ev.count ?? 0} filer fra ${ev.text ?? 'mappe'} …`);
			break;
		case 'message':
			if (ev.text) {
				statusText = ev.text;
				addLog(ev.text);
			}
			break;
		case 'done':
			phase = 'done';
			statusText = `Ferdig: ${ev.count ?? 0} plassert, ${ev.total ?? 0} hoppet over, ${ev.done ?? 0} pushet, ${ev.year ?? 0} feilet.`;
			addLog(statusText);
			break;
	}
}

async function start() {
	errorText = '';
	if (!project.trim()) {
		errorText = 'Prosjektnavn mangler.';
		return;
	}
	phase = 'waiting';
	currentFiles = [];
	log = [];
	statusText = 'Venter på kameraet …';
	try {
		await invoke('start_sync', {
			dir,
			project: project.trim(),
			year: yearText.trim() ? Number(yearText.trim()) : null,
			clientName: clientName || null,
			injectUrl: injectUrl || null
		});
	} catch (e) {
		phase = 'failed';
		errorText = String(e);
		addLog(`Feil: ${errorText}`);
	}
}

async function importFromFolder() {
	errorText = '';
	if (!project.trim()) {
		errorText = 'Prosjektnavn mangler.';
		return;
	}
	if (!sourceDir.trim()) {
		errorText = 'Kildemappe mangler.';
		return;
	}
	phase = 'downloading';
	currentFiles = [];
	log = [];
	statusText = 'Importerer fra mappe …';
	try {
		await invoke('import_folder', {
			sourceDir: sourceDir.trim(),
			dir,
			project: project.trim(),
			year: yearText.trim() ? Number(yearText.trim()) : null,
			clientName: clientName || null,
			injectUrl: injectUrl || null
		});
	} catch (e) {
		phase = 'failed';
		errorText = String(e);
		addLog(`Feil: ${errorText}`);
	}
}

async function pushAll() {
	if (!online) return;
	phase = 'pushing';
	statusText = 'Pusher uopplastede filer …';
	try {
		await invoke('push_all_pending', { dir, injectUrl });
	} catch (e) {
		phase = 'failed';
		errorText = String(e);
		addLog(`Feil: ${errorText}`);
	}
}

async function refreshTree() {
	if (!online || !dir) return;
	try {
		const count = await invoke<number>('refresh_tree', { dir, injectUrl });
		addLog(`Server-tre oppdatert (${count} prosjekter).`);
		await loadServerTree();
	} catch (e) {
		addLog(`Kunne ikke hente server-tre: ${e}`);
	}
}

async function loadServerTree() {
	if (!dir) return;
	try {
		const tree = await invoke<{ fetchedAt: number; projects: { year: number; name: string; imageCount: number | null }[] } | null>(
			'get_server_tree',
			{ dir }
		);
		serverProjects = tree?.projects ?? [];
		treeFetchedAt = tree?.fetchedAt ?? null;
	} catch (e) {
		addLog(`Kunne ikke lese server-tre: ${e}`);
	}
}

async function refreshProjects() {
	if (!dir) return;
	try {
		projects = await invoke('list_projects', { dir });
	} catch (e) {
		addLog(`Kunne ikke liste prosjekter: ${e}`);
	}
}

async function refreshAll() {
	await Promise.all([refreshProjects(), loadServerTree()]);
}

function pickExisting(name: string) {
	const p = serverProjects.find((sp) => sp.name === name);
	if (p) yearText = String(p.year);
	project = name;
}

	async function cancel() {
		await invoke('cancel_sync');
		addLog('Avbryter …');
	}

	$effect(() => {
		const unsubs: Promise<UnlistenFn>[] = [
			listen<SyncEvent>('sync-event', (e) => onEvent(e.payload)),
			listen<{ placed: number; skipped: number; uploaded: number; failed: number; project?: string }>(
				'sync-finished',
				(e) => {
					phase = 'done';
					statusText = `Ferdig: ${e.payload.placed} plassert, ${e.payload.skipped} hoppet over, ${e.payload.uploaded} pushet, ${e.payload.failed} feilet.`;
					addLog(statusText);
					refreshAll();
				}
			),
			listen<{ cancelled: boolean; error: string }>('sync-failed', (e) => {
				phase = e.payload.cancelled ? 'idle' : 'failed';
				statusText = e.payload.cancelled ? 'Avbrutt.' : `Feil: ${e.payload.error}`;
				errorText = e.payload.cancelled ? '' : e.payload.error;
				addLog(statusText);
			})
		];
		return () => {
			unsubs.forEach(async (u) => (await u)());
		};
	});

	$effect(() => {
		dir = localStorage.getItem('ft-dir') ?? '';
		injectUrl = localStorage.getItem('ft-inject-url') ?? '';
		project = localStorage.getItem('ft-project') ?? `X-T1 ${new Date().toISOString().slice(0, 10)}`;
		clientName = localStorage.getItem('ft-client-name') ?? clientName;
		yearText = localStorage.getItem('ft-year') ?? '';
		sourceDir = localStorage.getItem('ft-source-dir') ?? '';
		invoke<string>('default_dir').then((d) => {
			if (!dir) dir = d;
		});
		refreshAll();
		const save = () => {
			localStorage.setItem('ft-dir', dir);
			localStorage.setItem('ft-inject-url', injectUrl);
			localStorage.setItem('ft-project', project);
			localStorage.setItem('ft-client-name', clientName);
			localStorage.setItem('ft-year', yearText);
			localStorage.setItem('ft-source-dir', sourceDir);
		};
		const id = setInterval(save, 2000);
		// Oppdater prosjekter og (online) server-tre med jevne mellomrom
		const refresh = setInterval(() => {
			refreshProjects();
			if (online) refreshTree();
		}, 60_000);
		return () => {
			clearInterval(id);
			clearInterval(refresh);
		};
	});

	function fmtSize(b: number): string {
		if (b >= 1_000_000) return `${(b / 1_000_000).toFixed(1)} MB`;
		if (b >= 1_000) return `${(b / 1_000).toFixed(0)} kB`;
		return `${b} B`;
	}
</script>

<main>
	<header>
		<h1>Fuji Transfer</h1>
		<p class="subtitle">
			{cameraName || 'Fujifilm X-T1'} · PC AutoSave · bilde-inject
		</p>
	</header>

	<section class="card">
		<div class="status-row">
			<span class="dot" class:live={running} class:error={phase === 'failed'}></span>
			<span class="status">{statusText}</span>
			{#if overall !== null && running}
				<span class="overall">{overall}%</span>
			{/if}
		</div>

		{#if overall !== null}
			<div class="bar"><div class="fill" style:width="{overall}%"></div></div>
		{/if}

		<div class="controls">
			{#if !running}
				<button class="primary" onclick={start} disabled={!dir}>Synkroniser</button>
				<button class="secondary" onclick={importFromFolder} disabled={!dir || !sourceDir.trim()}>
					Importer fra mappe
				</button>
			{:else}
				<button class="danger" onclick={cancel}>Avbryt</button>
			{/if}
			{#if !dir}
				<span class="hint">Velg en biblioteksrot først.</span>
			{/if}
			{#if !online}
				<span class="hint offline">offline — lagres bare lokalt</span>
			{:else}
				<span class="hint online-dot">online</span>
			{/if}
		</div>

		{#if errorText}
			<p class="error">{errorText}</p>
		{/if}
	</section>

	{#if currentFiles.length > 0}
		<section class="card">
			<h2>Filer</h2>
			<ul class="files">
				{#each currentFiles as f (f.name)}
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

	<section class="card">
		<h2>Prosjekt</h2>
		<label>
			<span>Prosjektnavn (nytt eller eksisterende)</span>
			<input
				bind:value={project}
				placeholder="X-T1 2026-12-27"
				disabled={running}
				list="server-projects"
			/>
		</label>
		<datalist id="server-projects">
			{#each serverProjects as sp (sp.year + sp.name)}
				<option value={sp.name}>{sp.year}{sp.imageCount !== null ? ` (${sp.imageCount} bilder)` : ''}</option>
			{/each}
		</datalist>
		{#if online && serverProjects.length > 0}
			<p class="hint server-hint">
				På serveren:
				{#each serverProjects.slice(0, 8) as sp, i (sp.year + sp.name)}
					{#if i > 0}·{/if}
					<button class="linklike" onclick={() => pickExisting(sp.name)} disabled={running}
						>{sp.name}</button
					>
				{/each}
			</p>
		{/if}
		<label>
			<span>År (tomt = første bildes dato)</span>
			<input bind:value={yearText} placeholder="2026" disabled={running} />
		</label>
	</section>

	{#if projects.length > 0 || serverProjects.length > 0}
		<section class="card">
			<div class="list-head">
				<h2>Prosjekter</h2>
				<div class="list-actions">
					<button class="small" onclick={refreshAll} disabled={running}>Oppdater</button>
					{#if online}
						<button class="small" onclick={pushAll} disabled={running}>
							Push alle uopplastede
						</button>
					{/if}
				</div>
			</div>
			<ul class="projects">
				{#each projects as p (p.year + p.name)}
					<li>
						<span class="pname">{p.year}/{p.name}</span>
						<span class="pcount">{p.files} filer · {fmtSize(p.bytes)}</span>
						{#if p.files > 0 && p.uploaded >= p.files}
							<span class="tag done">opplastet</span>
						{:else if p.uploaded > 0}
							<span class="tag">{p.uploaded}/{p.files} opplastet</span>
						{:else}
							<span class="tag">ikke lastet opp</span>
						{/if}
						<span class="tag server-tag" class:onserver={p.onServer}>
							{p.onServer ? 'på server' : 'kun lokal'}</span
						>
					</li>
				{/each}
				{#each serverProjects as sp (sp.year + sp.name)}
					{#if !projects.some((p) => p.name === sp.name)}
						<li class="serveronly">
							<span class="pname">{sp.year}/{sp.name}</span>
							<span class="pcount"
								>{sp.imageCount ?? '?'} bilder på serveren</span
							>
							<span class="tag done server-tag onserver">kun på server</span>
						</li>
					{/if}
				{/each}
			</ul>
			{#if treeFetchedAt}
				<p class="hint">Server-tre hentet {new Date(treeFetchedAt * 1000).toLocaleString('nb-NO')}.</p>
			{/if}
		</section>
	{/if}

	<section class="card">
		<h2>Innstillinger</h2>
		<label>
			<span>Biblioteksrot (år/prosjekt-mapper)</span>
			<input bind:value={dir} placeholder="~/Pictures/Fuji" disabled={running} />
		</label>
		<label>
			<span>Klientnavn (kameraet søker etter dette)</span>
			<input bind:value={clientName} placeholder="Fredriks Mac" disabled={running} />
		</label>
		<label>
			<span>bilde-inject URL (tom = offline)</span>
			<input bind:value={injectUrl} placeholder="http://10.0.0.5:3000" disabled={running} />
		</label>
		<label>
			<span>Import fra mappe (minnekort / USB)</span>
			<input bind:value={sourceDir} placeholder="/Volumes/SD-kort" disabled={running} />
		</label>
	</section>

	{#if log.length > 0}
		<section class="card">
			<h2>Logg</h2>
			<ul class="log">
				{#each log as l}
					<li><span class="time">{l.time}</span> {l.text}</li>
				{/each}
			</ul>
		</section>
	{/if}
</main>

<style>
	main {
		max-width: 640px;
		margin: 0 auto;
		padding: 24px 20px 40px;
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	header h1 {
		margin: 0;
		font-size: 1.5rem;
		letter-spacing: -0.02em;
	}
	.subtitle {
		margin: 2px 0 0;
		color: var(--muted, #888);
		font-size: 0.85rem;
	}
	.card {
		background: var(--card, rgba(128, 128, 128, 0.08));
		border: 1px solid var(--border, rgba(128, 128, 128, 0.2));
		border-radius: 12px;
		padding: 16px;
	}
	.card h2 {
		margin: 0 0 10px;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--muted, #888);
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
	.overall {
		font-variant-numeric: tabular-nums;
		color: var(--muted, #888);
	}
	.bar {
		height: 6px;
		border-radius: 3px;
		background: rgba(128, 128, 128, 0.25);
		margin: 12px 0 0;
		overflow: hidden;
	}
	.fill {
		height: 100%;
		background: #34c759;
		transition: width 0.3s;
	}
	.controls {
		display: flex;
		gap: 12px;
		align-items: center;
		margin-top: 14px;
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
	button.secondary {
		background: var(--card, rgba(128, 128, 128, 0.1));
		color: inherit;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		font-weight: 500;
	}
	.offline {
		font-weight: 600;
	}
	.online-dot {
		color: #34c759;
		font-weight: 600;
	}
	.list-actions {
		display: flex;
		gap: 8px;
	}
	.server-tag {
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		border-radius: 999px;
		padding: 1px 8px;
	}
	.server-tag.onserver {
		color: #34c759;
		border-color: #34c759;
	}
	.serveronly {
		opacity: 0.7;
	}
	.server-hint {
		display: flex;
		flex-wrap: wrap;
		gap: 4px;
		align-items: center;
		margin: 0 0 10px;
	}
	button.linklike {
		background: none;
		border: none;
		color: #34c759;
		padding: 0;
		font-size: 0.8rem;
		font-weight: 500;
		text-decoration: underline;
		cursor: pointer;
	}
	button.danger {
		background: #ff453a;
		color: #fff;
	}
	button:disabled {
		opacity: 0.4;
		cursor: default;
	}
	.hint {
		color: var(--muted, #888);
		font-size: 0.85rem;
	}
	.error {
		margin: 10px 0 0;
		color: #ff453a;
		font-size: 0.9rem;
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
	label {
		display: grid;
		grid-template-columns: 220px 1fr;
		align-items: center;
		gap: 10px;
		margin-bottom: 10px;
		font-size: 0.9rem;
	}
	label span {
		color: var(--muted, #888);
	}
	.list-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.list-head h2 {
		margin: 0 0 0;
	}
	button.small {
		padding: 4px 12px;
		font-size: 0.8rem;
		background: var(--card, rgba(128, 128, 128, 0.1));
		color: inherit;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		font-weight: 400;
	}
	.projects {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.projects li {
		display: flex;
		align-items: center;
		gap: 10px;
		font-size: 0.9rem;
	}
	.pname {
		flex: 1;
		font-weight: 500;
	}
	.pcount {
		color: var(--muted, #888);
		font-size: 0.8rem;
		font-variant-numeric: tabular-nums;
	}
	input {
		background: transparent;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		border-radius: 8px;
		padding: 8px 10px;
		color: inherit;
		font: inherit;
	}
	input:focus {
		outline: none;
		border-color: #34c759;
	}
	.log {
		list-style: none;
		margin: 0;
		padding: 0;
		max-height: 200px;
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
