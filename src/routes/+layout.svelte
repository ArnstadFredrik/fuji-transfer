<script lang="ts">
	import favicon from '#lib/assets/favicon.svg';
	import HovedMeny from '#lib/components/nav/hoved-meny.svelte';
	import { Toast, ToastStabel } from '@arnstadfredrik/bilde-ui';
	import ImportDrawer from '#lib/components/import-drawer.svelte';
	import { app } from '#lib/appstate.svelte';
	import '@ui-sdk/core/web.css';
	import '@arnstadfredrik/bilde-ui/tema.css';
	import '../app.css';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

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
