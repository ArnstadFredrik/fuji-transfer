<script lang="ts">
	import { HovedMeny, type MenyPunkt } from '@arnstadfredrik/bilde-ui';
	import { app } from '#lib/appstate.svelte';
	import { FolderOpenIcon, HardDriveIcon, SettingsIcon, UploadIcon } from '@lucide/svelte';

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

	function velg(nokkel: string): void {
		app.detalj = null;
		app.tab = nokkel as 'import' | 'prosjekter' | 'innstillinger';
	}
</script>

<HovedMeny {punkter} {erAktiv} onVelg={velg}>
	{#snippet hoyre()}
		<span class="kilde">
			<HardDriveIcon aria-hidden="true" size={14} />
			{app.dir || 'velg biblioteksrot'}
		</span>
	{/snippet}
</HovedMeny>

<style>
	.kilde {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		font-size: 0.8rem;
		color: var(--ui-muted-foreground);
		max-width: 14rem;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
