// Tauri-app: ren SPA — ingen SSR. Ukontrollerte feiler lander da i
// +error.svelte (logget + «Til prosjektlisten») i stedet for SvelteKits
// stille 500-helside.
export const ssr = false;
export const prerender = false;
