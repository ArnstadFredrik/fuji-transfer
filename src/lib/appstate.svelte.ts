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
	state:
		| 'downloading' // fra kamera
		| 'importert' // plassert lokalt, ikke lastet opp
		| 'hasher' // beregner SHA-256
		| 'laster-opp' // opplasting pågår (done/total)
		| 'ferdig' // opplastet til serveren
		| 'skipped' // duplikat / finnes fra før
		| 'feilet';
	/** Full sti til filen når den er plassert (til thumbnail). */
	sti?: string;
	/** Årsak ved skipped/feilet (vises i draweren). */
	årsak?: string;
};

export type Jobb = {
	id: number;
	kilde: 'kamera' | 'mappe' | 'filer';
	prosjekt: string;
	aar: number | null;
	startet: number;
	status: 'kjoerer' | 'ferdig' | 'feilet';
	/** plassert / hoppet-over / opplastet / feilet */
	placed: number;
	skipped: number;
	uploaded: number;
	failed: number;
	tekst?: string;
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
	/** Full sti til plassert fil (thumbnail i draweren). */
	sti?: string;
	project?: string;
	reason?: string;
	text?: string;
};

/** Start en ny jobb i jobblisten; returnerer id (lagres i app.aktivJobbId). */
export function startJobb(
	kilde: Jobb['kilde'],
	prosjekt: string,
	aar: number | null
): number {
	const id = Date.now();
	app.jobber = [
		{
			id,
			kilde,
			prosjekt,
			aar,
			startet: Date.now(),
			status: 'kjoerer' as const,
			placed: 0,
			skipped: 0,
			uploaded: 0,
			failed: 0
		},
		...app.jobber
	].slice(0, 20);
	app.aktivJobbId = id;
	return id;
}

/** Marker jobb som ferdig/feilet med statistikk fra Done-eventet. */
export function avsluttJobb(
	status: Jobb['status'],
	stat: { placed: number; skipped: number; uploaded: number; failed: number } | null,
	tekst?: string
): void {
	app.jobber = app.jobber.map((j) =>
		j.id === app.aktivJobbId
			? {
					...j,
					status,
					placed: stat?.placed ?? j.placed,
					skipped: stat?.skipped ?? j.skipped,
					uploaded: stat?.uploaded ?? j.uploaded,
					failed: stat?.failed ?? j.failed,
					tekst
				}
			: j
	);
}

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
	rating: number;
	flag: boolean;
	tags: string[];
	rotasjon?: number;
	preview?: string | null;
	/** Samme innhold (SHA-256) finnes også her (serverens duplikatinfo). */
	duplikatAv?: string | null;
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
	/** Opplastings-/importjobber (jobblisten i Innstillinger). */
	jobber: [] as Jobb[],
	aktivJobbId: 0 as number,
	nyeMonterte: [] as string[],
	// Åpnet prosjekt i detaljvisning
	detalj: null as { year: number; name: string; onServer: boolean } | null,
	// Import-drawer: 'klar' = filer valgt, målet velges; 'kjorer' = jobb i gang
	drawer: null as null | { modus: 'klar' | 'kjorer'; source: string; files: string[] | null },
	// Kilder uten prosjekt ennå (staging) — flyttes når prosjektet er valgt
	staging: null as null | { path: string; year: number; files: number }
});

export function erIGang(): boolean {
	return app.phase !== 'idle' && app.phase !== 'done' && app.phase !== 'failed';
}

export function drawerSynlig(): boolean {
	return app.drawer !== null || app.staging !== null || erIGang();
}

/** Fuzzy: delstreng eller tegn i rekkefølge (subsekvens), på navn eller år. */
export function matcher(navn: string, aar: number, sokt: string): boolean {
	const sokt2 = sokt.trim().toLowerCase();
	if (!sokt2) return true;
	const n = navn.toLowerCase();
	const a = String(aar);
	const subsekvens = (tekst: string): boolean => {
		let i = 0;
		for (const tegn of sokt2) {
			i = tekst.indexOf(tegn, i);
			if (i === -1) return false;
			i += 1;
		}
		return true;
	};
	return n.includes(sokt2) || a.includes(sokt2) || subsekvens(n) || subsekvens(a);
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
