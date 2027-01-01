<script lang="ts">
	import { Channel, invoke } from '@tauri-apps/api/core';
	import {
		CheckCircleIcon,
		ChevronLeftIcon,
		ChevronRightIcon,
		CopyIcon,
		LoaderCircleIcon,
		RefreshCwIcon,
		RotateCcwIcon,
		RotateCwIcon,
		Trash2Icon
	} from '@lucide/svelte';
	import { Button } from '@ui-sdk/svelte/button';
	import { Dialog, DialogBackdrop, DialogContent, DialogTitle } from '@ui-sdk/svelte/dialog';
	import {
		app,
		addLog,
		avsluttJobb,
		erOnline,
		loggPersist,
		serverMetaCache,
		META_CACHE_FERSK_MS,
		prosjektUrl,
		opplastStatus,
		startJobb,
		startOpplastPolling,
		stoppOpplastPolling,
		type Bilde
	} from '../appstate.svelte';
	import { BildeGrid, BildeKort, BildeRating, Breadcrumbs, Filterbar, Merke, StorVisningSkall, Tomt } from '@arnstad/bilde-ui';
	import AvvisKnapp from './prosjekt/avvis-knapp.svelte';
	import BeholdKnapp from './prosjekt/behold-knapp.svelte';

	type GalleriBilde = {
		file: string;
		subfolder: string;
		raw: boolean;
		rating: number;
		flag: boolean;
		tags: string[];
		rotasjon: number;
		src: string | null;
		/** Samme innhold (SHA-256) finnes også her — serverens duplikatinfo. */
		duplikatAv: string | null;
		/** Server-prosjekt: meta går rett til serveren. Lokalt: sidecar + push. */
		kilde: 'server' | 'lokal';
		opplastet: boolean;
		/** Serverens meta_endret_ms — siste-vinner-konflikten mot lokal sidecar. */
		meta_endret_ms: number;
	};

	let bilder = $state<GalleriBilde[]>([]);
	let laster = $state(false);
	let feiltekst = $state('');
	/** Preview-filer med ferdig webp i .preview/ — animeres inn etterhvert. */
	let previewKlar = $state<Set<string>>(new Set());
	/** Tellerlinje ved Filterbar (som web-appen): flagget = valgt,
	 * rating −1 = avvist. */
	const valgteCount = $derived(bilder.filter((b) => b.flag).length);
	const avvisteCount = $derived(bilder.filter((b) => b.rating === -1).length);

	// Filterbar (kopiert fra bilde-inject)
	let minRating = $state(0);
	let flagModus = $state<'alle' | 'flagget' | 'uflagget'>('alle');
	let visAvviste = $state(false);
	let kunRaw = $state(true);
	// Storvisning: åpen + indeks i vist liste
	let viewerApen = $state(false);
	let viewerIndex = $state(0);

	const lokalKopi = $derived(
		app.projects.find(
			(p) => app.detalj && p.name === app.detalj.name && p.year === app.detalj.year
		) ?? null
	);
	/** Raden har en FAKTISK lokal kopi (filene ligger p disken). */
	const harLokalKopi = $derived(lokalKopi !== null && (lokalKopi.files ?? 0) > 0);
	let bilderKilde = $state<'server' | 'lokal'>('lokal');
	/** Nøkler (subfolder/file) for bildene som ligger lokalt — brukes til
	 * å skille lokale fra server-only bilder i utfyllingen. */
	let lokaleNokler = $state<Set<string>>(new Set());

	const kanVise = $derived(
		app.detalj !== null && (lokalKopi !== null || (app.detalj.onServer && erOnline()))
	);

	const synlige = $derived(
		bilder.filter((b) => {
			if (kunRaw && !b.raw) return false;
			if (!visAvviste && b.rating === -1) return false;
			if (minRating > 0 && (b.rating < minRating || b.rating === -1)) return false;
			if (flagModus === 'flagget' && !b.flag) return false;
			if (flagModus === 'uflagget' && b.flag) return false;
			return true;
		})
	);
	const current = $derived(synlige[viewerIndex] ?? null);

	// Opplastingsstatus for dette prosjektet (poll — dekker også
	// bakgrunnsjobben som kjører utenfor appen)
	const prosjektOpplast = $derived(
		app.detalj
			? opplastStatus.find(
					(s) => s.prosjekt === app.detalj!.name && (s.year === null || s.year === app.detalj!.year)
				) ?? null
			: null
	);

	/** Slett-kriteriene: lokal kopi vises, alt opplastet, online. */
	const kanSlette = $derived(
		erOnline() &&
			bilderKilde === 'lokal' &&
			prosjektOpplast !== null &&
			prosjektOpplast.total > 0 &&
			prosjektOpplast.opplastet >= prosjektOpplast.total
	);

	/** Slett-lokal-kopi-flyten (fase 3): modal + rapport. */
	let slettApen = $state(false);
	/** Overgangsmodus under sletting: grid-et viser server-bilder mens
	 * filene flyttes til papirkurven — lokal-grenen er deaktivert. */
	let slettOvergang = $state(false);
	let sletter = $state(false);
	let slettRapport = $state('');

	async function slettLokalKopi() {
		if (!app.detalj || sletter) return;
		sletter = true;
		slettRapport = '';
		try {
			// FASE 1 — hash-sjekk mot serveren (ingen endring enn)
			const f = await invoke<{ ok: boolean; antall?: number; mismatch?: number; rapport?: string }>(
				'slett_forbered',
				{ dir: app.dir, year: app.detalj.year, project: app.detalj.name }
			);
			if (!f.ok) {
				slettRapport = f.rapport ?? '';
				slettApen = false;
				addLog(`Sletting avbrutt: ${f.mismatch ?? '?'} mismatch — rapport i logg.`);
				return;
			}

			// OVERGANG — server-bildene inn og lokale ut FR filene forsvinner:
			// grid-et viser 'behandler'-tilstanden med previews fra serveren.
			slettOvergang = true;
			bilderKilde = 'server';
			const liste = await invoke<Bilde[]>('hent_server_bilder', {
				injectUrl: app.injectUrl,
				year: app.detalj.year,
				project: app.detalj.name
			});
			bilder = liste.map((b) => ({
				file: b.file,
				subfolder: b.subfolder,
				raw: b.raw,
				rating: b.rating,
				flag: b.flag,
				tags: b.tags,
				rotasjon: b.rotasjon ?? 0,
				src: serverPreviewUrl(b),
				duplikatAv: b.duplikatAv ?? null,
				kilde: 'server' as const,
				opplastet: true,
				meta_endret_ms: b.meta_endret_ms ?? 0
			}));
			addLog('Behandler: flytter lokal kopi til papirkurven …');

			// FASE 2 — papirkurv + db (hash-sjekken er nettopp gjennomfrt)
			const r = await invoke<{ slettet: boolean; antall?: number }>(
				'slett_fullfor',
				{ dir: app.dir, year: app.detalj.year, project: app.detalj.name }
			);
			addLog(`Lokal kopi slettet (${r.antall ?? 0} filer) — prosjektet vises fra serveren.`);
			slettApen = false;
			slettOvergang = false;
			if (app.detalj) app.detalj = { ...app.detalj, onServer: true };
			try {
				app.projects = await invoke('list_projects', { dir: app.dir });
			} catch {
				// 60 s-refreshen tar det uansett
			}
			await hentBilder();
		} catch (e) {
			// Feil under sletting: filene kan fortsatt ligge lokalt —
			// back til lokal visning slik at brukeren ser tilstanden.
			slettOvergang = false;
			slettApen = false;
			addLog(`Sletting feilet: ${e}`);
			await hentBilder();
		} finally {
			sletter = false;
		}
	}

	/** Synkroniseringsstatus for meta/sidecarer: 'alle' = ingen lokale
	 * endringer som venter, 'synkroniserer' = sender/mottar nå. */
	let synkStatus = $state<'alle' | 'synkroniserer'>('alle');

	// Poll opplastingsstatus mens visningen lever
	$effect(() => {
		startOpplastPolling();
		return () => stoppOpplastPolling();
	});

	/** Server-endringer på åpent prosjekt hentes periodisk: rating/flagg/
	 * tags/duplikat fra web-appen (eller andre klienter) merker radene her
	 * — uten å rive grid-et. Nye bilder (server-only) legges til fortløpende. */
	/** Merge én server-rade inn i visningen — kun STATUS, src røres ikke
	 * (lokale previews forblir lokale; server-only henter webp lazy). */
	function mergeServerMeta(b: Bilde) {
		const eksisterende = bilder.find((x) => nokkel(x) === nokkel(b));
		if (eksisterende) {
			// NYEST VINNER: serverens meta_endret_ms mot lokal sidecar-mtime
			// (meta_endret_ms på raden). En eldre lokal endring som ennå ikke
			// er sendt, overskriver ikke en nyere web-app-endring — serverens
			// verdier hentes inn i stedet.
			const serverTid = b.meta_endret_ms ?? 0;
			const lokalTid = eksisterende.meta_endret_ms ?? 0;
			if (serverTid > lokalTid) {
				eksisterende.rating = b.rating;
				eksisterende.flag = b.flag;
				eksisterende.tags = b.tags;
				eksisterende.meta_endret_ms = serverTid;
			}
			if (b.duplikatAv && !eksisterende.duplikatAv) {
				eksisterende.duplikatAv = b.duplikatAv;
			}
		} else if (bildeFinnesIkkeLokalt(b)) {
			bilder.push({
				file: b.file,
				subfolder: b.subfolder,
				raw: b.raw,
				rating: b.rating,
				flag: b.flag,
				tags: b.tags,
				rotasjon: b.rotasjon ?? 0,
				src: serverPreviewUrl(b),
				duplikatAv: b.duplikatAv ?? null,
				kilde: 'server',
				opplastet: true,
				meta_endret_ms: b.meta_endret_ms ?? 0
			});
		}
	}

	function synkMetaFraServer() {
		if (!app.detalj || !erOnline()) return;
		const cacheNokkel = `${app.detalj.year}/${app.detalj.name}`;
		const cachet = serverMetaCache[cacheNokkel];
		if (cachet && Date.now() - cachet.hentet < META_CACHE_FERSK_MS) {
			// Hover-forberedt (eller fersk poll): merge uten ekstra nettverks-tur
			for (const b of cachet.bilder) mergeServerMeta(b);
			return;
		}
		invoke<Bilde[]>('hent_server_bilder', {
			injectUrl: app.injectUrl,
			year: app.detalj.year,
			project: app.detalj.name
		})
			.then((liste) => {
				// Hold cache fersk mens strømmen kommer (samme data, kun meta)
				if (!serverMetaCache[cacheNokkel]) serverMetaCache[cacheNokkel] = { hentet: Date.now(), bilder: [] };
				for (const b of liste) {
					mergeServerMeta(b);
					serverMetaCache[cacheNokkel].bilder.push(b);
				}
			})
			.catch(() => {
				// Serveren kan være utilgjengelig — neste runde prøver igjen
			});
	}

	function bildeFinnesIkkeLokalt(b: Bilde): boolean {
		// Server-only bilder legges til; lokale rader finnes allerede
		return !bilder.some((x) => `${x.subfolder}/${x.file}` === `${b.subfolder}/${b.file}`);
	}

	$effect(() => {
		if (!app.detalj) return;
		const id = setInterval(() => {
			if (erOnline() && !laster) synkMetaFraServer();
		}, 30_000);
		return () => clearInterval(id);
	});

	function nokkel(b: { subfolder: string; file: string }): string {
		return `${b.subfolder}/${b.file}`;
	}

	/** Nettleseren lazy-loader (som web-appen): preview-protokollen
	 * genererer on-demand når img-en nærmer seg viewporten. */
	function visSrc(b: GalleriBilde): string | null {
		return b.src;
	}

	/** Bakgrunnsgenerering av webp-previews: hvert event (også ferdige fra
	 * før) låser opp kortet og animerer det inn. */
	function genererPreviewsBakgrunn() {
		if (!app.detalj || !app.dir) return;
		previewKlar = new Set();
		const kanal = new Channel<{
			file: string;
			subfolder: string;
			indeks: number;
			total: number;
			opprettet: boolean;
		}>();
		// Jobben vises i jobbmenyen og Jobber-fanen (aktive jobber)
		const jobbId = startJobb('previews', app.detalj.name, app.detalj.year);
		let ferdige = 0;
		let total = 0;
		kanal.onmessage = (f) => {
			previewKlar.add(`${f.subfolder}/${f.file}`);
			ferdige += 1;
			total = f.total || total;
		};
		invoke<number>('generer_previews', {
			dir: app.dir,
			year: app.detalj.year,
			project: app.detalj.name,
			onFerdig: kanal
		})
			.then((antall) => {
				avsluttJobb('ferdig', { placed: 0, skipped: 0, uploaded: antall, failed: 0 }, undefined, jobbId);
				addLog(`Previews generert for ${app.detalj?.name}: ${antall} bilder.`);
			})
			.catch((e) => {
				avsluttJobb('feilet', null, `Preview-generering: ${e}`, jobbId);
				addLog(`Preview-generering feilet: ${e}`);
			});
		void ferdige;
		void total;
	}

	// Holder viewer-indeksen i fanget når filteret endres
	$effect(() => {
		if (viewerIndex >= synlige.length) viewerIndex = Math.max(0, synlige.length - 1);
	});

	function lokalSti(b: { subfolder: string; file: string }): string | null {
		if (!app.detalj || !app.dir) return null;
		return `${app.dir}/${app.detalj.year}/${app.detalj.name}/${b.subfolder}/${b.file}`;
	}

	/** Server-previews hentes også via preview-protokollen (ureq i Rust). */
	function serverPreviewUrl(b: { preview?: string | null }): string | null {
		if (!app.detalj || !b.preview) return null;
		const url = prosjektUrl(app.detalj.year, app.detalj.name, `preview/${b.preview}`);
		return `preview://localhost/?url=${encodeURIComponent(url)}`;
	}

	/** Server-bildene som ikke ligger lokalt, legges til fortløpende
	 * (async — appen er allerede brukbar med lokale previews). */
	async function fyllUtFraServer() {
		if (!app.detalj) return;
		const liste = await invoke<Bilde[]>('hent_server_bilder', {
			injectUrl: app.injectUrl,
			year: app.detalj.year,
			project: app.detalj.name
		});
		for (const b of liste) {
			const nokkel = `${b.subfolder}/${b.file}`;
			if (lokaleNokler.has(nokkel)) {
				// Finnes lokalt — bare duplikat-info kan komme fra serveren
				const eksisterende = bilder.find(
					(x) => `${x.subfolder}/${x.file}` === nokkel
				);
				if (eksisterende && b.duplikatAv && !eksisterende.duplikatAv) {
					eksisterende.duplikatAv = b.duplikatAv;
				}
				continue;
			}
			bilder.push({
				file: b.file,
				subfolder: b.subfolder,
				raw: b.raw,
				rating: b.rating,
				flag: b.flag,
				tags: b.tags,
				rotasjon: b.rotasjon ?? 0,
				src: serverPreviewUrl(b),
				duplikatAv: b.duplikatAv ?? null,
				kilde: 'server',
				opplastet: true,
				meta_endret_ms: b.meta_endret_ms ?? 0
			});
		}
	}

	async function hentBilder() {
		if (!app.detalj) return;
		laster = true;
		feiltekst = '';
		bilder = [];
		viewerApen = false;
			loggPersist(`hentBilder: harLokalKopi=${harLokalKopi} overgang=${slettOvergang} onServer=${app.detalj?.onServer} online=${erOnline()} url=${app.injectUrl} projekter=${app.projects.length}`);
			if (slettOvergang) {
				// Under sletting: server-bilder er allerede hentet — ikke ror
				laster = false;
				return;
			}
			try {
				if (harLokalKopi) {
				// LOKAL FØRST: bildene ligger på disken — lokale previews er
				// umiddelbare og hentes fra disk, ikke over nett.
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
				lokaleNokler = new Set(bilder.map((b) => `${b.subfolder}/${b.file}`));
				// Previews genereres async i bakgrunnen — kortene animerer inn
				// efterhvert som webp-filene blir klare
				genererPreviewsBakgrunn();
				// Serverens vurderinger (web-app-flagging osv.) hentes umiddelbart —
				// ikke vent 30 s på første poll. Nyest vinner per bilde.
				if (erOnline()) synkMetaFraServer();
				// Server-bilder som ikke ligger lokalt (og duplikat-info) hentes
				// async i bakgrunnen og legges til fortløpende
				if (app.detalj.onServer && erOnline()) {
					fyllUtFraServer()
						.catch((e) => addLog(`Kunne ikke hente server-bilder: ${e}`))
						.finally(() => (laster = false));
				}
			} else if (app.detalj.onServer && erOnline()) {
				bilderKilde = 'server';
				loggPersist(`hent_server_bilder START (detalj=${app.detalj.year}/${app.detalj.name}, url=${app.injectUrl})`);
				// Rust sender hvert bilde via Channel idet NDJSON-linjen
				// ankommer — grid-et bygges fortløpende uten å blokkere
				// Alle bildene i ett invoke-svar: Channel-send fra
				// spawn_blocking kunne henge/deadlocke mot WebKit.
				const liste = await invoke<Bilde[]>('hent_server_bilder', {
					injectUrl: app.injectUrl,
					year: app.detalj.year,
					project: app.detalj.name
				});
				for (const b of liste) {
					try {
						bilder.push({
							file: b.file,
							subfolder: b.subfolder,
							raw: b.raw,
							rating: b.rating,
							flag: b.flag,
							tags: b.tags,
							rotasjon: b.rotasjon ?? 0,
							src: serverPreviewUrl(b),
							duplikatAv: b.duplikatAv ?? null,
							kilde: 'server',
							opplastet: true,
							meta_endret_ms: b.meta_endret_ms ?? 0
						});
					} catch (e) {
						const tekst = `Kortfeil for ${b.file ?? '?'}: ${e instanceof Error ? e.stack ?? e.message : String(e)}`;
						addLog(tekst);
						loggPersist(tekst);
						console.error(tekst);
					}
				}
				loggPersist(`hent_server_bilder FERDIG: ${liste.length} bilder`);
				addLog(`Server-strm ferdig: ${liste.length} bilder`);
			} else {
				bilderKilde = 'lokal';
				loggPersist('hentBilder: ELSE-gren (lokal uten server)');
				bilder = await hentLokaleBilder();
			}
		} catch (e) {
			// Serveren kan være utilgjengelig — fall tilbake til lokalt bibliotek
			if (harLokalKopi) {
				addLog(`Serveren svarer ikke (${e}) — viser lokale filer.`);
				bilderKilde = 'lokal';
				bilder = await hentLokaleBilder();
			} else {
				feiltekst = String(e);
			}
			loggPersist(`hentBilder catch: ${e instanceof Error ? e.stack ?? e.message : String(e)}`);
		} finally {
			laster = false;
		}
	}

	async function hentLokaleBilder(): Promise<GalleriBilde[]> {
		if (!app.detalj) return [];
		const lokale = await invoke<{
			file: string;
			subfolder: string;
			raw: boolean;
			rating: number;
			flag: boolean;
			tags: string[];
			uploaded: boolean;
			meta_mtime_ms: number;
		}[]>('list_local_bilder', {
			dir: app.dir,
			year: app.detalj.year,
			project: app.detalj.name
		});
		return lokale.map((l) => {
			const sti = lokalSti(l);
			return {
				file: l.file,
				subfolder: l.subfolder,
				raw: l.raw,
				rating: l.rating,
				flag: l.flag,
				tags: l.tags,
				rotasjon: 0,
				src: sti ? `preview://localhost/?sti=${encodeURIComponent(sti)}` : null,
				duplikatAv: null,
				kilde: 'lokal',
				opplastet: l.uploaded,
				// Lokal sidecar-mtime er den lokale endringstiden
				meta_endret_ms: l.meta_mtime_ms
			} satisfies GalleriBilde;
		});
	}

	async function settMeta(b: GalleriBilde, rating: number, flag: boolean) {
		if (!app.detalj) return;
		const gammel = b.rating;
		const gammelFlag = b.flag;
		b.rating = rating;
		b.flag = flag;
		const tags = b.tags;
		try {
			// 1. Lokal sidecar — alltid (biblioteket er kilden når serveren er borte)
			try {
				await invoke('oppdater_lokal_meta', {
					dir: app.dir,
					year: app.detalj.year,
					project: app.detalj.name,
					subfolder: b.subfolder,
					file: b.file,
					rating,
					tags,
					flag
				});
			} catch {
				// Filen kan ligge kun på serveren — serveren vinner
			}

			// 2. Serveren: lokale filer pushes først hvis de mangler der, så meta
			if (erOnline()) {
				synkStatus = 'synkroniserer';
				if (b.kilde === 'lokal' && !b.opplastet) {
					await invoke('push_fil', {
						dir: app.dir,
						year: app.detalj.year,
						project: app.detalj.name,
						subfolder: b.subfolder,
						file: b.file,
						injectUrl: app.injectUrl
					});
					b.opplastet = true;
				}
				if (b.kilde === 'server' || b.opplastet) {
					await invoke('server_meta', {
						injectUrl: app.injectUrl,
						year: app.detalj.year,
						project: app.detalj.name,
						file: b.file,
						subfolder: b.subfolder,
						rating,
						tags,
						rotasjon: b.rotasjon ?? 0,
						endret_tid: Math.floor(Date.now()),
						flag
					});
				}
			}
		} catch (e) {
			b.rating = gammel;
			b.flag = gammelFlag;
			addLog(`Kunne ikke lagre vurdering: ${e}`);
		} finally {
			synkStatus = 'alle';
		}
	}

	/* ---------------- storvisning ---------------- */

	function apneStorvisning(index: number) {
		viewerIndex = index;
		viewerApen = true;
	}

	function stepViewer(delta: number) {
		const neste = viewerIndex + delta;
		if (neste >= 0 && neste < synlige.length) viewerIndex = neste;
	}

	async function roter(delta: number) {
		if (!current) return;
		// Visningsrotasjon i sesjonen; server-prosjekter lagres via /roter
		current.rotasjon = (((current.rotasjon + delta) % 360) + 360) % 360;
		if ((current.kilde === 'server' || current.opplastet) && erOnline()) {
			try {
				const rotasjon = await invoke<number>('server_roter', {
					injectUrl: app.injectUrl,
					year: app.detalj?.year,
					project: app.detalj?.name,
					file: current.file,
					subfolder: current.subfolder,
					delta
				});
				current.rotasjon = rotasjon;
			} catch (e) {
				addLog(`Kunne ikke lagre rotasjon: ${e}`);
			}
		}
	}

	/** Avvis/behold flytter videre til neste (kun når tilstanden SETTES). */
	function avvisOgGaaVidere(b: GalleriBilde) {
		const satt = b.rating !== -1;
		settMeta(b, b.rating === -1 ? 0 : -1, b.flag);
		if (satt) stepViewer(1);
	}

	function beholdOgGaaVidere(b: GalleriBilde) {
		const satt = !(b.flag && b.rating !== -1);
		settMeta(b, b.rating, !(b.flag && b.rating !== -1));
		if (satt) stepViewer(1);
	}

	const erTouch =
		typeof matchMedia !== 'undefined' &&
		(matchMedia('(hover: none)').matches || matchMedia('(pointer: coarse)').matches);

	function isTextField(target: EventTarget | null): boolean {
		if (!(target instanceof HTMLElement)) return false;
		return (
			target.tagName === 'INPUT' ||
			target.tagName === 'TEXTAREA' ||
			target.tagName === 'SELECT' ||
			target.isContentEditable
		);
	}

	function handleKeydown(event: KeyboardEvent) {
		// Alle hurtigtaster gjelder kun i storskjermvisningen — i grid-et
		// skal piltastene ikke gjøre noe
		if (!viewerApen || event.defaultPrevented || isTextField(event.target)) return;
		if (event.key === 'ArrowRight') stepViewer(1);
		else if (event.key === 'ArrowLeft') stepViewer(-1);
		else if (/^[0-5]$/.test(event.key) && current) {
			settMeta(current, Number(event.key), current.flag);
		} else if (event.key === 'x' && current) {
			avvisOgGaaVidere(current);
		} else if (event.key === 'v' && current) {
			beholdOgGaaVidere(current);
		} else if (event.key === 'r' && current) {
			roter(90);
		} else if (event.key === 'R' && current) {
			roter(-90);
		} else return;
		event.preventDefault();
	}

	$effect(() => {
		if (app.detalj) {
			hentBilder();
		}
	});
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="stack">
	<div class="topp">
		<Breadcrumbs
			sti={[
				{ tekst: 'Prosjekter', onVelg: () => (app.detalj = null) },
				{ tekst: String(app.detalj?.year ?? '') },
				{ tekst: app.detalj?.name ?? '', aktiv: true }
			]}
		/>
		{#if kanVise}
			<div class="topp-handlinger">
				<Button
					class="liten"
					onclick={hentBilder}
					disabled={laster}
					title="Les bildene og vurderingene på nytt fra disk og server"
				>
					<RefreshCwIcon class={laster ? "snurr" : ""} size={14} aria-hidden="true" />
					{laster ? 'Laster …' : 'Oppdater'}
					<span class="chip" data-slot="chip">{bilder.length}</span>
				</Button>
				<Button
					class="liten destruktiv"
					onclick={() => (slettApen = true)}
					disabled={!kanSlette || sletter}
					title={kanSlette
						? 'Sletter den lokale kopien — alle filer verifiseres mot serveren først'
						: 'Kan bare slettes når alle filer er opplastet til serveren'}
					aria-label="Slett lokal kopi"
				>
					<Trash2Icon size={14} aria-hidden="true" />
				</Button>
			</div>
		{/if}
	</div>

	{#if !kanVise}
		<Tomt>Prosjektet finnes verken lokalt eller på serveren.</Tomt>
	{:else if feiltekst}
		<p class="feil">Kunne ikke hente bilder: {feiltekst}</p>
	{:else if bilder.length === 0 && !laster}
		<Tomt>Ingen bilder ennå.</Tomt>
	{:else}
		<div class="row verktoy">
			<Filterbar bind:minRating bind:flagModus bind:visAvviste bind:kunRaw />
			{#if bilderKilde === 'server'}
				<span class="kilde-merke" title="Ingen lokal kopi — bildene vises fra serveren">Fra serveren</span>
			{/if}

			{#if avvisteCount > 0 || valgteCount > 0}
				<span class="tellelinje">
					{#if valgteCount > 0}<span class="valgt-teller">⚑ {valgteCount} valgt</span>{/if}
					{#if avvisteCount > 0}<span class="avvist-teller">✗ {avvisteCount} avvist</span>{/if}
				</span>
			{/if}
			{#if prosjektOpplast && prosjektOpplast.opplastet < prosjektOpplast.total}
				<span class="opplast-status" role="status">
					<LoaderCircleIcon class="snurr" aria-hidden="true" size={12} />
					Laster opp: {prosjektOpplast.opplastet}/{prosjektOpplast.total}
					({Math.round((prosjektOpplast.opplastet * 100) / Math.max(1, prosjektOpplast.total))} %)
				</span>
			{:else if prosjektOpplast && prosjektOpplast.total > 0}
				<span class="opplast-status ferdig" role="status">
					<CheckCircleIcon aria-hidden="true" size={12} />
					Bilder lastet opp
				</span>
			{/if}
			{#if synkStatus === 'synkroniserer'}
				<span class="opplast-status" role="status">
					<LoaderCircleIcon class="snurr" aria-hidden="true" size={12} />
					Synkroniserer endringer …
				</span>
			{:else}
				<span class="synk-alle" role="status">Alle filer er synkronisert</span>
			{/if}
			<span class="hint">
				{synlige.length} av {bilder.length} vist ·
				{bilderKilde === 'lokal' ? 'lokale previews' : 'previews fra serveren'} ·
				klikk for storvisning
			</span>
		</div>
		<BildeGrid>
			{#each synlige as b, index (b.subfolder + '/' + b.file)}
				<div class="kort-celle">
					<BildeKort
						filnavn={b.file}
						src={visSrc(b)}
						avvist={b.rating === -1}
						valgt={b.flag}
						eager={index < 12}
						filnavnKlasse={b.raw ? 'raafil' : ''}
						onAapne={() => apneStorvisning(index)}
					>
						{#snippet meta()}
						{#if b.rating === -1}
							<Merke variant="feil">Avvist</Merke>
						{:else}
							<Merke variant={b.rating > 0 ? 'ok' : 'nøytral'}>
								{b.rating > 0 ? `${b.rating}★` : 'ikke vurdert'}
							</Merke>
						{/if}
						{#if b.flag}
							<Merke variant="ok">🚩 Valgt</Merke>
						{/if}
						{#if b.duplikatAv}
							<Merke variant="advarsel" ikon={CopyIcon} title={`Samme innhold finnes også: ${b.duplikatAv}`}>Duplikat</Merke>
						{/if}
					{/snippet}
					</BildeKort>
				</div>
			{/each}
		</BildeGrid>
	{/if}
</div>

<!-- Storvisning: navigering og hurtigtaster som bilde-inject -->
{#if slettRapport}
	<div class="slett-rapport" role="alert">
		<span>Sletting avbrutt — mismatch mellom lokale filer og serveren. Ingenting er slettet.</span>
		<Button class="liten" onclick={() => invoke('apne_i_finder', { sti: slettRapport })}>
			Åpne logg
		</Button>
		<button class="lukk" onclick={() => (slettRapport = '')} aria-label="Lukk">✕</button>
	</div>
{/if}

{#if slettApen}
	<Dialog bind:open={slettApen}>
		<DialogBackdrop />
		<DialogContent>
			<DialogTitle>Slett lokal kopi?</DialogTitle>
			<p class="slett-tekst">
				Alle lokale filer i dette prosjektet flyttes til papirkurven
				(gjenopprettbar). Server-kopien beholder bildene og vurderingene.
				Før sletting verifiseres <strong>hver fil</strong> med SHA-256 mot
				serveren — ved mismatch eller utilgjengelig server slettes ingenting.
			</p>
			<div class="slett-knapper">
				<Button class="liten" onclick={() => (slettApen = false)}>Avbryt</Button>
				<Button class="liten" onclick={slettLokalKopi} disabled={sletter}>
					{sletter ? 'Sjekker og sletter …' : 'Bekreft sletting'}
				</Button>
			</div>
		</DialogContent>
	</Dialog>
{/if}

<Dialog bind:open={viewerApen} closeOnOutsidePress={false}>
	<DialogBackdrop />
	<DialogContent class="storvisning">
		{#if current}
<StorVisningSkall src={current.src} alt={current.file} rotasjon={current.rotasjon ?? 0}>
{#snippet panel()}
<div class="stor-panel">
					<DialogTitle class="stor-tittel">{current.file}</DialogTitle>
					<p class="hint">
						{current.subfolder} · bilde {viewerIndex + 1} av {synlige.length}
					</p>
					{#if current.flag && current.rating !== -1}
						<p class="merke ok stor-status">🚩 Valgt</p>
					{/if}
					{#if current.rating === -1}
						<p class="merke feil-merke stor-status">Avvist</p>
					{/if}
					{#if current.duplikatAv}
						<p class="merke duplikat" title={`Samme innhold finnes også: ${current.duplikatAv}`}>
							<CopyIcon aria-hidden="true" size={11} /> Duplikat — samme innhold:
							{current.duplikatAv}
						</p>
					{/if}

					<div class="felt">
						<span class="felt-leder">Vurdering</span>
						<BildeRating
							ariaLabel="Vurdering"
							verdi={current.rating}
							onVelg={(verdi) => settMeta(current, verdi, current.flag)}
						/>
						<span class="hint snarvei-hint">Stjerner eller 0–5 på tastaturet</span>
					</div>

					<div class="felt">
						<span class="felt-leder">Avvis / behold</span>
						<div class="row">
							<AvvisKnapp
								avvist={current.rating === -1}
								onToggle={() => avvisOgGaaVidere(current)}
							/>
							<BeholdKnapp
								valgt={current.flag && current.rating !== -1}
								onToggle={() => beholdOgGaaVidere(current)}
							/>
						</div>
						<span class="hint snarvei-hint">
							x avviser, v flagger — begge går videre til neste bilde.
						</span>
					</div>

					<div class="felt">
						<span class="felt-leder">Rotasjon</span>
						<div class="row">
							<Button
								class="liten"
								onclick={() => roter(-90)}
								aria-label="Roter mot klokken"
							>
								<RotateCcwIcon aria-hidden="true" size={14} />
							</Button>
							<Button class="liten" onclick={() => roter(90)} aria-label="Roter med klokken">
								<RotateCwIcon aria-hidden="true" size={14} />
							</Button>
							<span class="hint snarvei-hint">r med klokken, R mot klokken</span>
						</div>
					</div>

					<div class="row stor-knapper">
						<Button disabled={viewerIndex === 0} onclick={() => stepViewer(-1)}>
							<ChevronLeftIcon aria-hidden="true" size={14} />
							Forrige
						</Button>
						<Button
							disabled={viewerIndex >= synlige.length - 1}
							onclick={() => stepViewer(1)}
						>
							Neste
							<ChevronRightIcon aria-hidden="true" size={14} />
						</Button>
						</div>
						</div>
						{/snippet}
						</StorVisningSkall>
		{/if}
	</DialogContent>
</Dialog>

<style>
	.topp {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 0.75rem;
	}
	.topp-handlinger {
		display: flex;
		align-items: center;
		gap: 0.5rem;
	}
	.topp .chip {
		font-size: 0.72rem;
		border: 1px solid var(--ui-border);
		border-radius: 999px;
		padding: 0.05rem 0.5rem;
		font-weight: 600;
	}
	
	.topp :global(button.destruktiv) {
		background: var(--ui-destructive, #dc2626);
		border-color: var(--ui-destructive, #dc2626);
		color: #fff;
	}
	.topp :global(button.destruktiv:hover:not(:disabled)) {
		background: var(--ui-destructive-hover, #b91c1c);
	}
	.topp :global(button.destruktiv:disabled) {
		opacity: 0.35;
		cursor: not-allowed;
	}

	.verktoy span.hint {
		margin-inline-start: auto;
	}

	.stor-status {
		font-size: 0.85rem;
		margin: 0;
	}

	:global(button.liten) {
		font-size: 0.85rem;
		padding: 0.3rem 0.8rem;
	}

	.feil {
		color: var(--ui-muted-foreground);
		font-size: 0.9rem;
	}

	.feil {
		color: var(--ui-destructive);
	}

	.hint {
		color: var(--ui-muted-foreground);
		font-size: 0.8rem;
	}
	.kort-celle {
		min-width: 0;
	}

	/* Bilder animeres inn idet previewen blir klar (src settes) */
	.kort-celle :global(img) {
		animation: bilde-inn 0.4s ease;
	}

	@keyframes bilde-inn {
		from {
			opacity: 0;
		}
		to {
			opacity: 1;
		}
	}

	.slett-rapport {
		display: flex;
		align-items: center;
		gap: 0.6rem;
		padding: 0.6rem 0.8rem;
		border-radius: 0.6rem;
		background: color-mix(in srgb, #c0392b 14%, transparent);
		font-size: 0.85rem;
	}

	.slett-rapport .lukk {
		margin-left: auto;
		background: none;
		border: none;
		cursor: pointer;
		color: inherit;
	}

	.slett-tekst {
		max-width: 42ch;
		color: var(--ui-muted-foreground);
	}

	.slett-knapper {
		display: flex;
		gap: 0.6rem;
		justify-content: flex-end;
	}

	.kilde-merke {
		padding: 0.2rem 0.55rem;
		border-radius: 999px;
		font-size: 0.72rem;
		background: color-mix(in srgb, var(--ui-accent) 22%, transparent);
		color: var(--ui-foreground);
	}

	.tellelinje {
		display: inline-flex;
		gap: 0.75rem;
		font-size: 0.8rem;
		color: var(--ui-muted-foreground);
	}

	.tellelinje .valgt-teller {
		color: var(--ui-primary);
	}

	.tellelinje .avvist-teller {
		color: var(--ui-danger, #c0392b);
	}

	.opplast-status {
		display: inline-flex;
		gap: 0.4rem;
		align-items: center;
		color: var(--ui-primary);
		font-size: 0.85rem;
		font-weight: 600;
		border: none;
		background: none;
	}

	.opplast-status.ferdig {
		color: var(--ui-primary);
	}

	.synk-alle {
		color: var(--ui-muted-foreground);
		font-size: 0.8rem;
	}

	.opplast-status :global(svg.snurr) {
		animation: snurr 1.1s linear infinite;
	}

	@keyframes snurr {
		to {
			transform: rotate(360deg);
		}
	}
	/* Dialog-bredde for storvisningen (pakken eier rad/bilde/panel-CSS,
	   men DialogContent-bredden er appens): samme mål som bilde-inject. */
	:global([data-slot='dialog-content'].storvisning) {
		max-width: min(94rem, 96vw);
		width: 94rem;
		max-height: 92vh;
	}
</style>
