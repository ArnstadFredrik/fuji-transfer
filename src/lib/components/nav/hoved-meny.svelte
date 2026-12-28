<script lang="ts">
	import { app } from '#lib/appstate.svelte';
	import {
		FolderOpenIcon,
		HardDriveIcon,
		SettingsIcon,
		UploadIcon
	} from '@lucide/svelte';
	import {
		NavigationMenu,
		NavigationMenuItem,
		NavigationMenuLink,
		NavigationMenuList
	} from '@ui-sdk/svelte/navigation-menu';

	const lenker = [
		{ id: 'import', tekst: 'Import', ikon: UploadIcon },
		{ id: 'prosjekter', tekst: 'Prosjekter', ikon: FolderOpenIcon },
		{ id: 'innstillinger', tekst: 'Innstillinger', ikon: SettingsIcon }
	] as const;

	function aktiv(id: (typeof lenker)[number]['id']): boolean {
		// Prosjekt-detaljvisningen hører under «Prosjekter» (som i bilde-inject)
		if (id === 'prosjekter') return app.detalj !== null || app.tab === 'prosjekter';
		return app.tab === id;
	}
</script>

<div class="meny">
	<NavigationMenu aria-label="Hovedmeny">
		<NavigationMenuList>
			{#each lenker as lenke (lenke.id)}
				<NavigationMenuItem>
					<NavigationMenuLink
						href="#"
						class="lenke"
						aria-current={aktiv(lenke.id) ? 'page' : undefined}
						onclick={(e) => {
							e.preventDefault();
							app.detalj = null;
							app.tab = lenke.id;
						}}
					>
						<lenke.ikon class="ikon" aria-hidden="true" />
						{lenke.tekst}
					</NavigationMenuLink>
				</NavigationMenuItem>
			{/each}
		</NavigationMenuList>
	</NavigationMenu>
	<span class="kilde">
		<HardDriveIcon aria-hidden="true" size={14} />
		{app.dir || 'velg biblioteksrot'}
	</span>
</div>

<style>
	.meny {
		max-width: 46rem;
		margin: 0 auto;
		display: flex;
		align-items: center;
	}

	.kilde {
		margin-inline-start: auto;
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

	.meny :global([data-slot='navigation-menu-list']) {
		gap: 0.375rem;
	}

	.meny :global(a.lenke) {
		flex-direction: row;
		gap: 0.4rem;
		align-items: center;
		padding: 0.375rem 0.85rem;
		border-radius: var(--ui-radius);
		font-weight: 500;
		text-decoration: none;
		color: var(--ui-muted-foreground);
	}

	.meny :global(a.lenke:hover),
	.meny :global(a.lenke:is([data-highlighted], :focus-visible)) {
		color: var(--ui-foreground);
		background: var(--ui-muted);
	}

	.meny :global(a.lenke[aria-current='page']) {
		background: var(--ui-primary);
		color: var(--ui-primary-foreground);
		font-weight: 600;
	}

	.meny :global(a.lenke[aria-current='page'] .ikon) {
		color: var(--ui-primary-foreground);
	}

	.meny :global(a.lenke[aria-current='page']:hover),
	.meny :global(a.lenke[aria-current='page']:is([data-highlighted], :focus-visible)) {
		background: var(--ui-primary);
		color: var(--ui-primary-foreground);
	}

	.meny :global(.ikon) {
		width: 0.9rem;
		height: 0.9rem;
	}
</style>
