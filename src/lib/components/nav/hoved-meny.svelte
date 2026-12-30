<script lang="ts">
	import { HovedMeny, JobbMeny, type JobbMenyRad, type MenyPunkt } from '@arnstadfredrik/bilde-ui';
	import { app, erOnline } from '#lib/appstate.svelte';
	import { FolderOpenIcon, HardDriveIcon, ServerIcon, SettingsIcon, UploadIcon } from '@lucide/svelte';

	const punkter: MenyPunkt[] = [
		{ nokkel: 'import', tekst: 'Import', ikon: UploadIcon },
		{ nokkel: 'prosjekter', tekst: 'Prosjekter', ikon: FolderOpenIcon },
		{ nokkel: 'innstillinger', tekst: 'Innstillinger', ikon: SettingsIcon }
	];

	function erAktiv(nokkel: string): boolean {
		// Prosjekt-detaljvisningen hører under «Prosjekter» (som i bilde-inject)
		if (nokkel === 'prosjekter') return app.detalj !== null || app.tab === 'prosjekter';
		return app.tab === nokkel;
	}

	function jobbRad(j: (typeof app.jobber)[number]): JobbMenyRad {
		const status =
			j.status === 'kjoerer' ? 'kjoerer' : j.status === 'feilet' ? 'feil' : 'ferdig';
		const detalj =
			j.status === 'kjoerer'
				? j.kilde === 'previews'
					? 'Genererer previews …'
					: 'Laster opp …'
				: j.status === 'feilet'
					? `Feilet${j.tekst ? ` — ${j.tekst}` : ''}`
					: j.kilde === 'previews'
						? `${j.uploaded} previews`
						: `${j.uploaded} opplastet · ${j.skipped} hoppet over${j.failed > 0 ? ` · ${j.failed} feilet` : ''}`;
		return { id: String(j.id), tittel: j.prosjekt || 'Staging', detalj, status };
	}

	const rader = $derived(app.jobber.map(jobbRad));

	function velg(nokkel: string): void {
		app.detalj = null;
		app.tab = nokkel as 'import' | 'prosjekter' | 'innstillinger';
	}
</script>

<HovedMeny {punkter} {erAktiv} onVelg={velg}>
	{#snippet hoyre()}
			<span
				class="kilde"
				title={app.dir || 'velg biblioteksrot'}
				aria-label={app.dir ? `Bibliotek: ${app.dir}` : 'velg biblioteksrot'}
			>
				<HardDriveIcon aria-hidden="true" size={14} />
			</span>
			<span class="modus" title={erOnline() ? `Online · ${app.injectUrl}` : 'Offline — ingen server lagret'}>
				{#if erOnline()}
					<ServerIcon aria-hidden="true" size={14} />
					<span class="prikk" aria-hidden="true"></span>
				{:else}
					<span class="prikk av" aria-hidden="true"></span>
				{/if}
			</span>
			<JobbMeny jobber={rader} tittel="Opplastingsjobber" tomTekst="Ingen opplastingsjobber ennå." />
	{/snippet}
</HovedMeny>

<style>
	.kilde {
		display: flex;
		align-items: center;
		color: var(--ui-muted-foreground);
		flex: none;
		cursor: default;
	}

	.modus {
		display: flex;
		align-items: center;
		gap: 0.25rem;
		color: var(--ui-muted-foreground);
		flex: none;
		cursor: default;
	}

	.prikk {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: #2e9e5b;
	}

	.prikk.av {
		background: var(--ui-muted-foreground);
		opacity: 0.6;
	}
</style>
