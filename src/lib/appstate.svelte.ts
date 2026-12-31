// Delt app-tilstand for alle faner (Svelte 5 runes).

import { invoke, Channel } from '@tauri-apps/api/core';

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
	/** Preview-thumbnailen feilet (vis status-ikon i stedet). */
	thumbFeilet?: boolean;
	/** Årsak ved skipped/feilet (vises i draweren). */
	årsak?: string;
};

export type Jobb = {
	id: number;
	kilde: 'kamera' | 'mappe' | 'filer' | 'previews';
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

/**
 * Pågående opplasting akkurat nå: null når ingenting lastes, ellers
 * antall filer som gjenstår og samlet fremdrift i prosent.
 */
export function lasterOppNaa(): { gjenstaar: number; prosent: number } | null {
	const aktive = app.currentFiles.filter(
		(f) =>
			f.state === 'laster-opp' ||
			f.state === 'hasher' ||
			f.state === 'importert' ||
			f.state === 'downloading'
	);
	if (aktive.length === 0) return null;
	// Samlet prosent over AKTIVE og ferdige: en fil som er opplastet teller 100 %
	const alle = app.currentFiles.filter((f) => f.state !== 'skipped' && f.state !== 'feilet');
	const done = alle.reduce((a, f) => {
		if (f.state === 'ferdig') return a + 100;
		return a + (f.total ? Math.min(100, Math.round((f.done * 100) / f.total)) : 0);
	}, 0);
	const prosent = alle.length > 0 ? Math.round(done / alle.length) : 0;
	return { gjenstaar: aktive.length, prosent };
}

/** Marker jobb som ferdig/feilet med statistikk fra Done-eventet. */
export function avsluttJobb(
	status: Jobb['status'],
	stat: { placed: number; skipped: number; uploaded: number; failed: number } | null,
	tekst?: string,
	id = app.aktivJobbId
): void {
	app.jobber = app.jobber.map((j) =>
		j.id === id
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
	/** Serverens meta_endret_ms (siste-vinner-konflikten) — server-strømmen. */
	meta_endret_ms?: number;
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
	/** Totalt antall filer kameraet listet (fra Listing-eventet). */
	kameraTotal: null as number | null,
	/** Samtidige opplastinger til serveren (1-5). */
	opplastingsSamtidighet: 3 as number,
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

/** Prediktiv server-meta-cache (hover-forbereder): nøkkel «år/navn» →
 * bilder + hentet-tidspunkt. Svelte 5-proxyer det dypere nivået, så
 * mutasjon av hentet/bilder er reaktiv. */
export const serverMetaCache = $state<{
	[nokkel: string]: { hentet: number; bilder: Bilde[] };
}>({});

/** Cache-hits ferskere enn dette anses som aktuelle (ms). */
export const META_CACHE_FERSK_MS = 20_000;

/**
 * Prediktiv forhåndshenting: henter serverens per-bilde-meta (status, ikke
 * bildeinnhold) og cacher den. Kalles ved hover i prosjektoversikten, så
 * prosjekt-åpningen har fersk status klar uten ekstra tur.
 */
export async function forberedServerMeta(
	injectUrl: string,
	year: number,
	name: string
): Promise<void> {
	if (!injectUrl.trim()) return;
	const nokkel = `${year}/${name}`;
	if (
		serverMetaCache[nokkel] &&
		Date.now() - serverMetaCache[nokkel].hentet < META_CACHE_FERSK_MS
	) {
		return; // fersk nok
	}
	const bilder: Bilde[] = [];
	const kanal = new Channel<Bilde>();
	kanal.onmessage = (b) => bilder.push(b);
	await invoke<number>('hent_server_bilder', {
		injectUrl,
		year,
		project: name,
		onBilde: kanal
	});
	serverMetaCache[nokkel] = { hentet: Date.now(), bilder };
}

export function erOnline(): boolean {
	return app.injectUrl.trim().length > 0;
}

/** Persistert feillogg: frontend.log i ~/.fuji-transfer — overlever
 * krsj/omstart (addLog er kun in-memory). Feiler stille. */
export function loggPersist(tekst: string) {
	try {
		void invoke('logg_linje', { tekst });
	} catch {
		/* logging skal aldri kaste */
	}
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

/** Opplastingsstatus per prosjekt (fra state.json, poll hvert 10. sekund).
 * Dekker også opplasting som kjører i bakgrunnsjobben UTENFOR appen —
 * currentFiles fanger bare opplasting appen selv gjør. */
export type OpplastRad = {
	prosjekt: string;
	year: number | null;
	total: number;
	opplastet: number;
};
export const opplastStatus: OpplastRad[] = $state([]);
let opplastTimer: ReturnType<typeof setInterval> | null = null;

/** Én manuell poll av opplastingsstatusen. */
export async function pollOpplasting(): Promise<void> {
	if (!app.dir) return;
	try {
		const nye = await invoke<OpplastRad[]>('hent_opplasting_status', { dir: app.dir });
		opplastStatus.splice(0, opplastStatus.length, ...nye);
	} catch {
		// stille — viser forrige status
	}
}

/** Start polling (idempotent) — brukes av prosjektvisning og Innstillinger. */
export function startOpplastPolling(): void {
	if (opplastTimer) return;
	pollOpplasting();
	opplastTimer = setInterval(pollOpplasting, 4_000);
}

/** Stopp polling (kalles når visningen rives ned). */
export function stoppOpplastPolling(): void {
	if (opplastTimer) {
		clearInterval(opplastTimer);
		opplastTimer = null;
	}
}
