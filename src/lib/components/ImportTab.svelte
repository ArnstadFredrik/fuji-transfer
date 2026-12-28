<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { getCurrentWebview } from '@tauri-apps/api/webview';
	import { FolderInputIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { app, addLog, erIGang, erOnline } from '../appstate.svelte';

	// Monterte volum som er kjent fra før (ikke foreslå igjen)
	let kjente = $state<string[]>([]);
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
	<!-- Nytt montert volum-forslag -->
	{#if !erIGang() && app.nyeMonterte.length > 0}
		<section class="forslag">
			{#each app.nyeMonterte as m (m)}
				<div class="forslags-rad">
					<span><strong>{m}</strong> er montert</span>
					<Button class="liten" onclick={() => aapneDrawer(m, null)}>Importer …</Button>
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
		onclick={() => aapneDrawer('', null)}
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
		{#if app.errorText}
			<p class="feiltekst">{app.errorText}</p>
		{/if}
	</section>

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
	.forslag {
		display: flex;
		flex-direction: column;
		gap: 0.4rem;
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

	.kort {
		padding: 1rem 0.25rem;
	}

	.kort h2 {
		margin: 0 0 0.6rem;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--ui-muted-foreground);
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
