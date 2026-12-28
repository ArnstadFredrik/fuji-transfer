<script lang="ts">
	import { CircleXIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';

	let { avvist, onToggle }: { avvist: boolean; onToggle: () => void } = $props();
</script>

<Button class="avvis" aria-pressed={avvist} onclick={onToggle}>
	<CircleXIcon aria-hidden="true" />
	{#if avvist}
		Avvist — trykk for å angre
	{:else}
		Avvis bildet
	{/if}
	<span class="snarvei">(x)</span>
</Button>

<style>
	/* class og aria-pressed havner på Buttonens rot via rest-props, derfor :global */
	:global(button.avvis) {
		gap: 0.4rem;
	}

	:global(button.avvis[aria-pressed='true']) {
		border-color: light-dark(#b91c1c, #f87171);
		color: light-dark(#b91c1c, #f87171);
		background: light-dark(rgba(220, 38, 38, 0.1), rgba(220, 38, 38, 0.2));
	}

	:global(button.avvis svg) {
		width: 0.9rem;
		height: 0.9rem;
	}

	.snarvei {
		opacity: 0.6;
		font-size: 0.78rem;
	}
</style>
