<script lang="ts">
	import favicon from '#lib/assets/favicon.svg';
	import HovedMeny from '#lib/components/nav/hoved-meny.svelte';
	import { Toast, ToastStabel } from '@arnstad/bilde-ui';
	import ImportDrawer from '#lib/components/import-drawer.svelte';
	import { invoke } from '@tauri-apps/api/core';
	import { listen, type UnlistenFn } from '@tauri-apps/api/event';
	import { app, addLog, avsluttJobb, erIGang, erOnline, loggPersist, startJobb } from '#lib/appstate.svelte';
	import '@ui-sdk/core/web.css';
	import '@arnstad/bilde-ui/tema.css';
	import '../app.css';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	// DIAGNOSE: hver layout-mount logges persistert
	$effect(() => {
		loggPersist(`layout-mount ${Date.now()}`);
	});

	// Global sikkerhetsnett: uhndterte feiler/rejections logges i stedet
	// for  bli stille kastet videre til SvelteKit-feilstaten.
	if (typeof window !== 'undefined') {
		window.addEventListener('unhandledrejection', (e) => {
			const r = e.reason;
			const tekst = r instanceof Error ? r.stack ?? r.message : String(r);
			addLog(`Uhandtert feil: ${tekst}`);
			loggPersist(`unhandledrejection: ${tekst}`);
			console.error('Uhandtert rejection:', r);
		});
		window.addEventListener('error', (e) => {
			addLog(`Klientfeil: ${e.message} (${e.filename}:${e.lineno})`);
			loggPersist(`error: ${e.message} (${e.filename}:${e.lineno})`);
			console.error('Klientfeil:', e.error ?? e.message);
		});
	}

// Toast ved fullførte/feilede opplastingsjobber (koblet til jobblisten).
let toasts = $state<{ id: number; status: 'ferdig' | 'feil'; tittel: string; detalj?: string }[]>([]);
let sett = new Map<number, string>();

$effect(() => {
	for (const j of app.jobber) {
		const status = j.status === 'kjoerer' ? 'kjoerer' : j.status === 'feilet' ? 'feil' : 'ferdig';
		const forrige = sett.get(j.id);
		if (forrige === 'kjoerer' && status !== 'kjoerer') {
			const detalj =
				status === 'feil'
					? `Feilet${j.tekst ? ` — ${j.tekst}` : ''}`
					: `${j.uploaded} opplastet${j.skipped > 0 ? ` · ${j.skipped} hoppet over` : ''}`;
			toasts = [...toasts, { id: j.id, status, tittel: j.prosjekt || 'Staging', detalj }];
			setTimeout(() => (toasts = toasts.filter((t) => t.id !== j.id)), 6000);
		}
		sett.set(j.id, status);
	}
});

// Automatisk fortsettelse av opplasting: state.json er arbeidslisten
// (uploaded-map per prosjekt) — push_all_pending leser den og laster opp
// alt som mangler, for ALLE lokale prosjekter. Kjøres ved appstart og
// hvert 2. minutt når serveren er konfigurert og ingen manuell jobb går.
let forrigeAutoPush = 0;
$effect(() => {
	// Reager på online/offline-skifter
	const online = erOnline();
	const igang = erIGang();
	if (!online || igang) return;
	const naa = Date.now();
	if (naa - forrigeAutoPush < 120_000) return;
	forrigeAutoPush = naa;
	invoke('push_all_pending', { dir: app.dir, injectUrl: app.injectUrl })
		.then(() => addLog('Auto-opplasting: uopplastede filer synkronisert.'))
		.catch((e) => {
			// «jobb allerede i gang» er ufarlig — stille
		});
});
</script>

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>Fuji Transfer</title>
</svelte:head>

<header class="topp">
	<HovedMeny />
</header>

<ImportDrawer />

{#if toasts.length}
	<ToastStabel>
		{#each toasts as t (t.id)}
			<Toast status={t.status} tittel={t.tittel} detalj={t.detalj} />
		{/each}
	</ToastStabel>
{/if}

<main>
	{@render children()}
</main>

<style>
	.topp {
		position: sticky;
		top: 0;
		z-index: 10;
		padding-block: 0.5rem;
		background: var(--ui-background);
		border-block-end: 1px solid var(--ui-border);
	}
</style>
