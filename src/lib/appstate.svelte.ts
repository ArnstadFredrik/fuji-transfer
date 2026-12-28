// Delt app-tilstand for alle faner (Svelte 5 runes).

export type Phase =
	| 'idle'
	| 'waiting'
	| 'registered'
	| 'connected'
	| 'downloading'
	| 'pushing'
	| 'done'
	| 'failed';

export type FileProgress = {
	name: string;
	done: number;
	total: number;
	state: 'downloading' | 'done' | 'skipped';
};

export type SyncEvent = {
	type: string;
	camera?: string;
	file?: string;
	done?: number;
	total?: number;
	count?: number;
	year?: number;
	mappe?: string;
	project?: string;
	reason?: string;
	text?: string;
};

export type ProjectInfo = {
	year: number;
	name: string;
	files: number;
	bytes: number;
	uploaded: number;
	uploadedAt: number | null;
	onServer: boolean;
};

export type ServerProject = { year: number; name: string; imageCount: number | null };

export type Bilde = {
	file: string;
	subfolder: string;
	raw: boolean;
	preview: string | null;
	rating: number;
	flag: boolean;
	tags: string[];
	rotasjon?: number;
};

export const app = $state({
	tab: 'import' as 'import' | 'prosjekter' | 'innstillinger',
	dir: '',
	clientName: 'Fredriks Mac',
	injectUrl: '',
	project: '',
	yearText: '',
	sourceDir: '',
	phase: 'idle' as Phase,
	statusText: 'Klar.',
	cameraName: '',
	errorText: '',
	currentFiles: [] as FileProgress[],
	log: [] as { time: string; text: string }[],
	projects: [] as ProjectInfo[],
	serverProjects: [] as ServerProject[],
	treeFetchedAt: null as number | null,
	// Monterte volum som er oppdaget men ikke håndtert ennå
	nyeMonterte: [] as string[],
	// Åpnet prosjekt i detaljvisning
	detalj: null as { year: number; name: string; onServer: boolean } | null
});

export function erIGang(): boolean {
	return app.phase !== 'idle' && app.phase !== 'done' && app.phase !== 'failed';
}

export function erOnline(): boolean {
	return app.injectUrl.trim().length > 0;
}

export function addLog(text: string) {
	const time = new Date().toLocaleTimeString('nb-NO', {
		hour: '2-digit',
		minute: '2-digit',
		second: '2-digit'
	});
	app.log = [...app.log.slice(-200), { time, text }];
}

export function fmtSize(b: number): string {
	if (b >= 1_000_000) return `${(b / 1_000_000).toFixed(1)} MB`;
	if (b >= 1_000) return `${(b / 1_000).toFixed(0)} kB`;
	return `${b} B`;
}

export function injectBase(): string {
	return app.injectUrl.trim().replace(/\/$/, '');
}

/** Server-URL for et prosjekts bilder/preview/meta. */
export function prosjektUrl(year: number, name: string, hva: string): string {
	return `${injectBase()}/prosjekt/${year}/${encodeURIComponent(name)}/${hva}`;
}
