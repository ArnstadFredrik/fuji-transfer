<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
	import { Button } from '@ui-sdk/svelte/button';
	import { Field, FieldDescription, FieldLabel } from '@ui-sdk/svelte/field';
	import { Input } from '@ui-sdk/svelte/input';
	import { app, addLog, erOnline, erIGang } from '../appstate.svelte';

	let tester = $state(false);

	async function testTilkobling() {
		if (!erOnline()) return;
		tester = true;
		try {
			const count = await invoke<number>('refresh_tree', {
				dir: app.dir,
				injectUrl: app.injectUrl
			});
			addLog(`bilde-inject: tilkobling OK — ${count} prosjekter i treet.`);
		} catch (e) {
			addLog(`bilde-inject: tilkobling feilet — ${e}`);
		} finally {
			tester = false;
		}
	}
</script>

<div class="stack">
	<section class="kort">
		<h2>bilde-inject server</h2>
		<Field>
			<FieldLabel>Server-URL</FieldLabel>
			<Input
				bind:value={app.injectUrl}
				placeholder="http://10.0.0.5:3000"
				disabled={erIGang()}
				autocomplete="off"
				inputmode="url"
			/>
			<FieldDescription>Tom = offline (alt lagres bare lokalt)</FieldDescription>
		</Field>
		<div class="row">
			<Button
				class="liten"
				onclick={testTilkobling}
				disabled={!erOnline() || tester || erIGang()}
			>
				{tester ? 'Tester …' : 'Test tilkobling og hent prosjekt-tre'}
			</Button>
			{#if erOnline()}
				<span class="hint online">konfigurert</span>
			{/if}
		</div>
		{#if app.treeFetchedAt}
			<p class="hint">
				Prosjekt-tre sist hentet {new Date(app.treeFetchedAt * 1000).toLocaleString('nb-NO')}.
			</p>
		{/if}
	</section>

	<section class="kort">
		<h2>Kamera</h2>
		<Field>
			<FieldLabel>Klientnavn (kameraet søker etter dette)</FieldLabel>
			<Input bind:value={app.clientName} placeholder="Fredriks Mac" disabled={erIGang()} />
		</Field>
	</section>

	<section class="kort">
		<h2>Bibliotek</h2>
		<Field>
			<FieldLabel>Biblioteksrot (år/prosjekt-mapper)</FieldLabel>
			<Input bind:value={app.dir} placeholder="~/Pictures/Fuji" disabled={erIGang()} />
		</Field>
		<Field>
			<FieldLabel>Standard år (tomt = første bildes dato)</FieldLabel>
			<Input bind:value={app.yearText} placeholder="2026" inputmode="numeric" disabled={erIGang()} />
		</Field>
	</section>
</div>

<style>
	.kort {
		background: var(--ui-background);
		border: 1px solid var(--ui-border);
		border-radius: var(--ui-radius);
		padding: 1rem;
	}

	.kort h2 {
		margin: 0 0 0.6rem;
		font-size: 0.8rem;
		text-transform: uppercase;
		letter-spacing: 0.08em;
		color: var(--ui-muted-foreground);
	}

	.row {
		margin-block-start: 0.6rem;
	}

	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.85rem;
	}

	.online {
		color: var(--ui-primary);
		font-weight: 600;
	}

	:global(button.liten) {
		font-size: 0.85rem;
		padding: 0.3rem 0.8rem;
	}
</style>
