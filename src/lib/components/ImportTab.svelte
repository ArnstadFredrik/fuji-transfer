<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { getCurrentWebview } from '@tauri-apps/api/webview';
	import {
		CameraIcon,
		FolderInputIcon,
		HardDriveIcon,
		MemoryStickIcon,
		UsbIcon
	} from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Dropzone } from '@arnstadfredrik/bilde-ui';
	import { app, addLog, erIGang, erOnline, startJobb, avsluttJobb } from '../appstate.svelte';

	type MountInfo = { path: string; name: string; kind: 'kamera' | 'sd' | 'usb' | 'disk' };

	// Monterte volum som er kjent fra før (ikke logg igjen)
	let kjente = $state<string[]>([]);
	/** Alle monterte volum — vises som kildekort. */
	let monterte = $state<MountInfo[]>([]);
	let dragOver = $state(false);

	const ikonFor: Record<MountInfo['kind'], typeof CameraIcon> = {
		kamera: CameraIcon,
		sd: MemoryStickIcon,
		usb: UsbIcon,
		disk: HardDriveIcon
	};

	/** Kildekort med ikon-komponent (runes-vennlig mapping). */
	const kort = $derived(monterte.map((m) => ({ ...m, Ikon: ikonFor[m.kind] })));

	async function listMounts() {
		try {
			const mounts = await invoke<MountInfo[]>('list_mounts');
			monterte = mounts;
			const nye = mounts.map((m) => m.path).filter((m) => !kjente.includes(m));
			for (const m of mounts) {
				if (!kjente.includes(m.path)) kjente = [...kjente, m.path];
			}
			app.nyeMonterte = [];
			for (const m of nye) {
				addLog(`Montert volum oppdaget: ${m}`);
			}
		} catch {
			// /Volumes finnes ikke på alle plattformer — stille
		}
	}

	/** Åpne draweren i klar-modus (filer eller mappe som kilde). */
	function aapneDrawer(source: string, files: string[] | null) {
		app.drawer = { modus: 'klar', source, files };
	}

	async function startCamera() {
		app.errorText = '';
		app.phase = 'waiting';
		app.currentFiles = [];
		app.statusText = 'Venter på kameraet …';
		app.drawer = { modus: 'kjorer', source: 'kamera', files: null };
		startJobb('kamera', app.project || 'Staging', null);
		try {
			// Prosjektet velges i draweren når filene er på Mac-en
			await invoke('start_sync', {
				dir: app.dir,
				project: null,
				year: app.yearText.trim() ? Number(app.yearText.trim()) : null,
				clientName: app.clientName || null,
				injectUrl: app.injectUrl || null
			});
		} catch (e) {
			app.phase = 'failed';
			app.errorText = String(e);
			app.drawer = null;
			avsluttJobb('feilet', null, app.errorText);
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
					aapneDrawer(p, erMappe ? null : [p]);
				} else {
					aapneDrawer(paths[0], paths);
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
	<!-- Kilder: kameraet alltid, ellers kort for hvert montert volum -->
	{#if !erIGang()}
		<section class="kilder">
			<h3>Kilder</h3>
			<div class="kort-rad">
				<button
					type="button"
					class="kildekort"
					onclick={startCamera}
					disabled={!app.dir}
					aria-label="Synkroniser fra kamera"
				>
					<span
						class="sync-indikator"
						data-paa={erIGang() && app.drawer?.source === 'kamera' ? '' : undefined}
						title={erIGang() && app.drawer?.source === 'kamera' ? 'Synkronisering på' : 'Synkronisering av'}
					></span>
					<span class="kort-ikon"><CameraIcon aria-hidden="true" /></span>
					<span class="kort-navn">{app.cameraName || 'Fujifilm X-T1'}</span>
					<span class="kort-type">Synkroniser fra kamera</span>
				</button>
				{#each kort as m (m.path)}
					<button
						type="button"
						class="kildekort"
						onclick={() => aapneDrawer(m.path, null)}
						aria-label={`Importer fra ${m.name}`}
					>
						<span class="kort-ikon"><m.Ikon aria-hidden="true" /></span>
						<span class="kort-navn">{m.name}</span>
						<span class="kort-type">{m.kind === 'kamera' ? 'Kamera' : m.kind === 'sd' ? 'Minnekort' : m.kind === 'usb' ? 'USB' : 'Disk'}</span>
					</button>
				{/each}
			</div>
		</section>
	{/if}

	<!-- Dropzone (pakke-komponent, samme uttrykk som web-appen) -->
	<Dropzone
		deaktivert={erIGang()}
		dragOver={dragOver}
		onAapne={() => aapneDrawer('', null)}
	>
		<FolderInputIcon class="ikon" aria-hidden="true" />
		{#if erIGang()}
			<p>En jobb kjører …</p>
		{:else}
			<p><strong>Dropp bilder her</strong> — eller klikk for å velge kilde</p>
			<p data-slot="hint">Minnekort, USB-kamera eller mapper fra Mac-en</p>
		{/if}
	</Dropzone>

	<!-- Kamera -->
	<section class="kort">
		<p class="status {app.phase === 'failed' ? 'feil' : ''}">{app.statusText}</p>
		<div class="row">
			{#if erIGang()}
				<Button data-variant="destructive" onclick={cancel}>Avbryt</Button>
			{/if}
			<span data-slot="hint">{app.cameraName || 'Fujifilm X-T1'} · PC AutoSave</span>
			{#if !erOnline()}
				<span data-slot="hint">offline — lagres bare lokalt</span>
			{:else}
				<span data-slot="hint" class="online">online</span>
			{/if}
		</div>
		{#if app.errorText}
			<p class="feiltekst">{app.errorText}</p>
		{/if}
	</section>

</div>

<style>
	.kilder h3 {
		margin: 0;
		font-size: 0.85rem;
		text-transform: uppercase;
		letter-spacing: 0.06em;
		color: var(--ui-muted-foreground);
	}

	.kort-rad {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(9rem, 100%), 1fr));
		gap: 0.75rem;
	}

	.kildekort {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 0.3rem;
		padding: 1rem 0.75rem;
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
		background: var(--ui-card, var(--ui-background));
		color: inherit;
		font: inherit;
		cursor: pointer;
		text-align: center;
		transition:
			border-color 0.12s ease,
			background 0.12s ease;
	}

	.kildekort:hover {
		border-color: var(--ui-primary);
		background: var(--ui-muted);
	}

	.kort-ikon :global(svg) {
		width: 1.6rem;
		height: 1.6rem;
		color: var(--ui-muted-foreground);
	}

	.kildekort:hover .kort-ikon :global(svg) {
		color: var(--ui-primary);
	}

	.kort-navn {
		font-weight: 600;
		font-size: 0.9rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		max-width: 100%;
	}

	.kort-type {
		font-size: 0.72rem;
		color: var(--ui-muted-foreground);
		text-transform: uppercase;
		letter-spacing: 0.05em;
	}

	:global(.dropson) {
		width: 100%;
		color: var(--ui-foreground);
		font-weight: 400;
	}

	:global(.dropson .ikon) {
		width: 1.4rem;
		height: 1.4rem;
	}

	:global(.dropson p) {
		margin: 0.15rem 0;
	}

	.kort {
		padding: 1rem 0.25rem;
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

	.online {
		color: var(--ui-primary);
		font-weight: 600;
	}

.sync-indikator {
		position: absolute;
		inset-block-start: 0.45rem;
		inset-inline-end: 0.45rem;
		width: 0.6rem;
		height: 0.6rem;
		border-radius: 999px;
		background: var(--ui-muted-foreground);
		opacity: 0.5;
	}

	.sync-indikator[data-paa] {
		background: var(--ui-primary);
		opacity: 1;
		animation: sync-puls 1.4s ease-in-out infinite;
	}

	@keyframes sync-puls {
		0%,
		100% {
			box-shadow: 0 0 0 0 color-mix(in srgb, var(--ui-primary) 45%, transparent);
		}
		50% {
			box-shadow: 0 0 0 0.3rem color-mix(in srgb, var(--ui-primary) 45%, transparent);
		}
	}
</style>