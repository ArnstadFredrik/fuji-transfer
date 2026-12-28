<script lang="ts">
	import { FlagIcon } from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';

	let { valgt, onToggle }: { valgt: boolean; onToggle: () => void } = $props();
</script>

<Button class="behold" aria-pressed={valgt} onclick={onToggle}>
	<FlagIcon aria-hidden="true" />
	{#if valgt}
		Valgt — trykk for å angre
	{:else}
		Behold bildet
	{/if}
	<span class="snarvei">(v)</span>
</Button>

<style>
	/* class og aria-pressed havner på Buttonens rot via rest-props, derfor :global */
	:global(button.behold) {
		gap: 0.4rem;
	}

	:global(button.behold[aria-pressed='true']) {
		border-color: light-dark(#15803d, #4ade80);
		color: light-dark(#15803d, #4ade80);
		background: light-dark(rgba(22, 163, 74, 0.1), rgba(74, 222, 128, 0.15));
	}

	:global(button.behold svg) {
		width: 0.9rem;
		height: 0.9rem;
	}

	.snarvei {
		opacity: 0.6;
		font-size: 0.78rem;
	}
</style>
