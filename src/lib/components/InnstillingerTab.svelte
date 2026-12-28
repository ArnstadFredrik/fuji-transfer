<script lang="ts">
	import { invoke } from '@tauri-apps/api/core';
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

<main>
	<section class="card">
		<h2>bilde-inject server</h2>
		<label>
			<span>Server-URL</span>
			<input
				bind:value={app.injectUrl}
				placeholder="http://10.0.0.5:3000"
				disabled={erIGang()}
			/>
		</label>
		<div class="controls">
			<button class="small" onclick={testTilkobling} disabled={!erOnline() || tester || erIGang()}>
				{tester ? 'Tester …' : 'Test tilkobling og hent prosjekt-tre'}
			</button>
			{#if erOnline()}
				<span class="hint onlinetag">konfigurert</span>
			{:else}
				<span class="hint">tom = offline (alt lagres bare lokalt)</span>
			{/if}
		</div>
		{#if app.treeFetchedAt}
			<p class="hint">
				Prosjekt-tre sist hentet {new Date(app.treeFetchedAt * 1000).toLocaleString('nb-NO')}.
			</p>
		{/if}
	</section>

	<section class="card">
		<h2>Kamera</h2>
		<label>
			<span>Klientnavn (kameraet søker etter dette)</span>
			<input bind:value={app.clientName} placeholder="Fredriks Mac" disabled={erIGang()} />
		</label>
	</section>

	<section class="card">
		<h2>Bibliotek</h2>
		<label>
			<span>Biblioteksrot (år/prosjekt-mapper)</span>
			<input bind:value={app.dir} placeholder="~/Pictures/Fuji" disabled={erIGang()} />
		</label>
		<label>
			<span>Standard år (tomt = første bildes dato)</span>
			<input bind:value={app.yearText} placeholder="2026" disabled={erIGang()} />
		</label>
	</section>
</main>

<style>
	main {
		display: flex;
		flex-direction: column;
		gap: 16px;
	}
	label {
		display: grid;
		grid-template-columns: 240px 1fr;
		align-items: center;
		gap: 10px;
		margin-bottom: 10px;
		font-size: 0.9rem;
	}
	label span {
		color: var(--muted, #888);
	}
	.controls {
		display: flex;
		align-items: center;
		gap: 10px;
		flex-wrap: wrap;
	}
	button.small {
		padding: 4px 12px;
		font-size: 0.8rem;
		background: var(--card, rgba(128, 128, 128, 0.1));
		color: inherit;
		border: 1px solid var(--border, rgba(128, 128, 128, 0.3));
		font-weight: 400;
		border-radius: 8px;
	}
	button.small:disabled {
		opacity: 0.4;
	}
	.hint {
		color: var(--muted, #888);
		font-size: 0.85rem;
	}
	.onlinetag {
		color: #34c759;
		font-weight: 600;
	}
</style>
