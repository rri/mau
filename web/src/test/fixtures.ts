// Mock content for page and component tests: a small, realistic library
// (active, inactive, finished, and never-started books, with progress on known
// dates), a signed-in reader, and a fixed "today".

import { vi } from 'vitest';
import { screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import type { Me } from '#lib/api/generated/Me.ts';
import type { WorkRow } from '#lib/api/generated/WorkRow.ts';
import { auth } from '#lib/auth.svelte.ts';
import { library } from '#lib/library.svelte.ts';
import { cloneData, emptyData, tagKey, type Data } from '#lib/sync/apply.ts';

/** Today in the tests: Wednesday 11 November 2026, 09:00 in Berlin. */
export const TODAY = '2026-11-11';

/** Moves a book's progress slider with the keyboard (the arrow keys step
 *  a page, or 1%), then leaves it, which saves. */
export async function slide(title: string, keys = '{ArrowRight}') {
	const s = screen.getByRole('slider', { name: `Progress in ${title}` });
	s.focus();
	await userEvent.keyboard(keys);
	s.blur();
}

export function freezeTime(iso = '2026-11-11T08:00:00Z') {
	vi.useFakeTimers({ toFake: ['Date'] });
	vi.setSystemTime(new Date(iso));
}

export const ME: Me = {
	id: 'u1',
	username: 'rri',
	display_name: 'R. Reader',
	bio: 'Slow reader of long novels.',
	time_zone: 'Europe/Berlin',
	is_admin: true,
	two_factor: false,
	google_books: false
};

export function signIn(me: Partial<Me> = {}, signup_mode: 'open' | 'invite' | 'closed' = 'invite') {
	auth.me = { ...ME, ...me };
	auth.status = { me: auth.me, signup_mode, setup_required: false };
	auth.ready = true;
}

export function signOut(
	signup_mode: 'open' | 'invite' | 'closed' = 'invite',
	setup_required = false
) {
	auth.me = null;
	auth.status = { me: null, signup_mode, setup_required };
	auth.ready = true;
}

type BookSpec = {
	id: string;
	title: string;
	author: string;
	/** a rank string; lower sorts first */
	rank?: string;
	active?: boolean;
	pages?: number;
	year?: number;
	/** current reading: position and total; omit for a never-started book */
	reading?: {
		pos: number;
		total: number;
		started: string;
		finished?: string | null;
		unit?: 'pages' | 'percent';
		/** A percent reading's page count, if known. */
		pages?: number | null;
	};
	/** extra finished readings */
	finished?: string[];
	tags?: string[];
	copies?: { format: string; location: string }[];
	rating?: number;
	notes?: string;
	added?: string;
	/** forward progress events: [date, from, to] */
	events?: [string, number, number][];
	cover?: string | null;
};

let seq = 0;
const id = (p: string) => `${p}${++seq}`;

export function work(
	spec: Pick<BookSpec, 'id' | 'title' | 'author' | 'pages' | 'year' | 'cover'>
): WorkRow {
	return {
		id: 'w-' + spec.id,
		title: spec.title,
		first_year: spec.year ?? null,
		cover: spec.cover ?? null,
		private: false,
		suggested: false,
		people: [{ name: spec.author, role: 'author' }],
		editions: [
			{
				id: 'e-' + spec.id,
				work_id: 'w-' + spec.id,
				publisher: 'Ace',
				binding: 'Paperback',
				year: spec.year ?? null,
				isbn13: null,
				pages: spec.pages ?? null,
				cover: null,
				private: false
			}
		]
	};
}

export function addBook(d: Data, b: BookSpec) {
	const w = work(b);
	d.works.set(w.id, w);
	d.books.set(b.id, {
		id: b.id,
		library_ids: ['lib-personal'],
		work_id: w.id,
		rank: b.rank ?? 'V',
		active: b.active ?? false,
		rating: b.rating ?? 0,
		notes: b.notes ?? '',
		title_override: null,
		authors_override: null,
		cover_override: null,
		added_at: Date.parse((b.added ?? '2026-10-01') + 'T10:00:00Z'),
		deleted: false,
		clock: {}
	});
	for (const f of b.finished ?? []) {
		// IDs sort like real ones (UUIDv7, by creation time): older readings first,
		// and all before readings the app creates during a test.
		const rid = id('000rf');
		d.readings.set(rid, {
			id: rid,
			book_id: b.id,
			started_on: '2026-01-01',
			finished_on: f,
			unit: 'pages',
			total: b.pages ?? 300,
			pos: b.pages ?? 300,
			pages: null,
			pos_clock: '',
			deleted: false,
			clock: {}
		});
	}
	if (b.reading) {
		const rid = '00r-' + b.id;
		d.readings.set(rid, {
			id: rid,
			book_id: b.id,
			started_on: b.reading.started,
			finished_on: b.reading.finished ?? null,
			unit: b.reading.unit ?? 'pages',
			total: b.reading.total,
			pos: b.reading.pos,
			pages: b.reading.pages ?? null,
			pos_clock: '',
			deleted: false,
			clock: {}
		});
		for (const [date, from, to] of b.events ?? []) {
			const eid = id('ev');
			d.events.set(eid, {
				id: eid,
				reading_id: rid,
				hlc: `${date}-${String(seq).padStart(6, '0')}`,
				local_date: date,
				from_page: from,
				to_page: to,
				unit: b.reading.unit ?? 'pages',
				deleted: false
			});
		}
	}
	for (const t of b.tags ?? [])
		d.tags.set(tagKey(b.id, t), { book_id: b.id, tag: t, present: true, clock: '' });
	for (const c of b.copies ?? []) {
		const cid = id('c');
		d.copies.set(cid, {
			id: cid,
			book_id: b.id,
			library_id: 'lib-personal',
			format: c.format,
			location: c.location,
			edition_id: 'e-' + b.id,
			deleted: false,
			clock: {}
		});
	}
	return d;
}

/** A library of the reader's (`others`: co-owners' display names). */
export function addLibrary(
	d: Data,
	id: string,
	name: string,
	{ isDefault = false, others = [] as string[] } = {}
) {
	d.libraries.set(id, {
		id,
		name,
		default: isDefault,
		owners: [
			{ username: ME.username, display_name: ME.display_name, me: true },
			...others.map((o) => ({ username: o.toLowerCase(), display_name: o, me: false }))
		],
		created_at: d.libraries.size
	});
}

/** The sample library most tests use. */
export function sampleLibrary(): Data {
	const d = emptyData();
	addLibrary(d, 'lib-personal', 'Personal Library', { isDefault: true });
	addBook(d, {
		id: 'lhod',
		title: 'The Left Hand of Darkness',
		author: 'Ursula K. Le Guin',
		rank: 'B',
		active: true,
		pages: 304,
		year: 1969,
		reading: { pos: 140, total: 304, started: '2026-10-15' },
		events: [
			['2026-10-20', 0, 100],
			['2026-11-09', 100, 120],
			['2026-11-10', 120, 134],
			[TODAY, 134, 140]
		],
		tags: ['classics', 'sci-fi'],
		copies: [{ format: 'Paperback', location: 'Living room' }]
	});
	addBook(d, {
		id: 'mm',
		title: 'Middlemarch',
		author: 'George Eliot',
		rank: 'C',
		active: true,
		pages: 880,
		year: 1871,
		reading: { pos: 299, total: 880, started: '2026-09-01' },
		events: [['2026-11-10', 250, 299]],
		tags: ['classics']
	});
	addBook(d, {
		id: 'se',
		title: 'Station Eleven',
		author: 'Emily St. John Mandel',
		rank: 'D',
		pages: 333,
		tags: ['book club'],
		added: '2026-10-21'
	});
	addBook(d, {
		id: 'bk',
		title: 'The Brothers Karamazov',
		author: 'Fyodor Dostoevsky',
		rank: 'E',
		pages: 796,
		reading: { pos: 310, total: 796, started: '2026-06-01' },
		events: [['2026-08-01', 0, 310]]
	});
	addBook(d, {
		id: 'pir',
		title: 'Piranesi',
		author: 'Susanna Clarke',
		pages: 245,
		finished: ['2026-10-28'],
		rating: 5,
		tags: ['fantasy'],
		copies: [{ format: 'Hardcover', location: 'Bedroom' }]
	});
	return d;
}

/** Puts `d` on screen as the signed-in reader's library. */
export function useLibrary(d: Data = sampleLibrary()) {
	// As if synced: the server copy and the view agree, with nothing unsent.
	const lib = library as unknown as { server: Data; outbox: unknown[]; userId: string | null };
	lib.server = cloneData(d);
	lib.outbox = [];
	// Opened already, so the app shell doesn't open the (absent) IndexedDB store.
	lib.userId = auth.me?.id ?? ME.id;
	library.view = d;
	library.ready = true;
	library.online = true;
	library.pending = 0;
	return d;
}

/** A fetch stub answering by method and path; unmatched calls fail loudly. */
/** A canned answer, or a function of the request body (whatever the page sent). */
type Route = ((body: any) => unknown) | Response | object | null;

export function mockApi(routes: Record<string, Route>) {
	const fn = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
		const url = new URL(String(input), 'http://localhost');
		const key = `${(init?.method ?? 'GET').toUpperCase()} ${url.pathname.replace(/^\/api/, '')}`;
		const r = routes[key];
		if (r === undefined) throw new Error(`unexpected request ${key}`);
		const body = init?.body ? JSON.parse(String(init.body)) : undefined;
		const value = await (typeof r === 'function' ? r(body) : r);
		if (value instanceof Response) return value;
		return new Response(JSON.stringify(value), {
			status: 200,
			headers: { 'content-type': 'application/json' }
		});
	});
	vi.stubGlobal('fetch', fn);
	return fn;
}
