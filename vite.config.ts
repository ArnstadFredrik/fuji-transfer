import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

/** @type {import('@sveltejs/kit').Config} */
const config = {
	compilerOptions: {
		// Force runes mode for the project, except for libraries. Can be removed in svelte 6.
		runes: ({ filename }: { filename: string }) =>
			filename.split(/[/\\]/).includes('node_modules') ? undefined : true
	},

	adapter: adapter({
		// Tauri: statisk SPA bygget inn i appen
		fallback: 'index.html',
		pages: '../src-tauri/dist',
		assets: '../src-tauri/dist'
	})
};

export default defineConfig({
	plugins: [sveltekit(config)],

	// Tauri-forventninger: fast port, ikke tøm skjermen ved feil
	clearScreen: false,
	envPrefix: ['VITE_', 'TAURI_ENV_'],
	server: {
		port: 1420,
		strictPort: true,
		watch: { ignored: ['**/src-tauri/**'] }
	}
});
