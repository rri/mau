// Libraries (spec §5a): the list, a new one, a library's page (renaming,
// the default, owners), leaving one, and the default in Settings › Account.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import Libraries from './catalog/libraries/+page.svelte';
import LibraryPage from './catalog/libraries/[library]/+page.svelte';
import Account from './settings/account/+page.svelte';
import { library } from '#lib/library.svelte.ts';
import { toasts } from '#lib/toast.svelte.ts';
import { at, nav } from '../../test/app-mocks.ts';
import {
	addLibrary,
	freezeTime,
	mockApi,
	sampleLibrary,
	signIn,
	useLibrary
} from '../../test/fixtures.ts';

/** JSON body of the last request to `path`. */
const body = (fetch: ReturnType<typeof mockApi>, path: string) =>
	JSON.parse(
		String(
			fetch.mock.calls.findLast(([u, init]) => String(u) === '/api' + path && init?.body)![1]!.body
		)
	);

/** The sample library, with a shared "Household" holding two of its books. */
function twoLibraries() {
	const d = sampleLibrary();
	addLibrary(d, 'house', 'Household', { others: ['Priya'] });
	d.books.set('pir', { ...d.books.get('pir')!, library_ids: ['house', 'lib-personal'] });
	d.books.set('se', { ...d.books.get('se')!, library_ids: ['house'] });
	return useLibrary(d);
}

/** Said before making any library the default. */
const DW =
	'New books you add go into this library by default. Books may also be copied here without your action, for instance, a book you’ve read or noted, if a co-owner removes it from another library you share.';

beforeEach(() => {
	freezeTime();
	signIn();
	vi.spyOn(library, 'sync').mockResolvedValue();
});

describe('Libraries', () => {
	it('LIB-01 lists the libraries with their books, the default, and who they’re shared with', () => {
		twoLibraries();
		at('/catalog/libraries');
		render(Libraries);
		const cards = screen.getAllByRole('link').filter((a) => a.closest('.cards'));
		expect(cards.map((c) => c.getAttribute('href'))).toEqual([
			'/catalog/libraries/lib-personal',
			'/catalog/libraries/house'
		]);
		expect(cards[0]).toHaveTextContent(/^Personal Library\s*Default\s*4 books$/);
		expect(cards[1]).toHaveTextContent(/^Household\s*with Priya\s*2 books$/);
	});

	it('LIB-02 a new library needs a name; created, it opens', async () => {
		useLibrary();
		at('/catalog/libraries');
		const fetch = mockApi({
			'POST /libraries': {
				id: 'office',
				name: 'Office',
				default: false,
				owners: [],
				created_at: 9
			}
		});
		render(Libraries);
		const make = screen.getByRole('button', { name: 'Create library' });
		expect(make).toBeDisabled();
		await userEvent.type(screen.getByLabelText('Name'), 'Office');
		await userEvent.click(make);
		expect(body(fetch, '/libraries')).toEqual({ name: 'Office' });
		expect(library.sync).toHaveBeenCalled();
		expect(toasts.current?.message).toBe('Created Office');
		expect(nav.goto).toHaveBeenCalledWith('/catalog/libraries/office');
	});

	it('LIB-02 offline, libraries can’t be made', () => {
		useLibrary();
		library.online = false;
		at('/catalog/libraries');
		render(Libraries);
		expect(screen.getByText('Libraries need a connection.')).toBeInTheDocument();
		expect(screen.getByLabelText('Name')).toBeDisabled();
	});

	it('LIB-03 a library’s page: rename it (for everyone), make it the default, its owners', async () => {
		twoLibraries();
		at('/catalog/libraries/house', { library: 'house' });
		const fetch = mockApi({ 'PATCH /libraries/house': {} });
		render(LibraryPage);
		expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Householdwith Priya');
		expect(screen.getByText('2 books')).toBeInTheDocument();
		expect(screen.queryByText(/by default/)).toBeNull();
		expect(
			screen.getByText('Renaming it renames it for everyone who owns it.')
		).toBeInTheDocument();
		const owners = screen.getByRole('heading', { name: 'Owners' }).parentElement!;
		expect(owners).toHaveTextContent('R. Reader @rri (you)');
		expect(owners).toHaveTextContent('Priya @priya');
		const name = screen.getByLabelText('Library name');
		await userEvent.clear(name);
		await userEvent.type(name, 'Our Books');
		await userEvent.click(screen.getByRole('button', { name: 'Rename' }));
		expect(body(fetch, '/libraries/house')).toEqual({ name: 'Our Books' });
		expect(toasts.current?.message).toBe('Renamed');
		// Asked first, every time; Cancel changes nothing.
		fetch.mockClear();
		await userEvent.click(screen.getByRole('button', { name: 'Make default' }));
		let ask = screen.getByRole('dialog', { name: 'Make Household your default library?' });
		expect(ask).toHaveTextContent(DW);
		await userEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
		expect(screen.queryByRole('dialog')).toBeNull();
		expect(fetch).not.toHaveBeenCalled();
		await userEvent.click(screen.getByRole('button', { name: 'Make default' }));
		ask = screen.getByRole('dialog', { name: 'Make Household your default library?' });
		await userEvent.click(within(ask).getByRole('button', { name: 'Make default' }));
		expect(body(fetch, '/libraries/house')).toEqual({ default: true });
		expect(toasts.current?.message).toBe('Household is your default library');
	});

	it('LIB-04 the default library can’t be left: with only one, create another; else choose one', () => {
		useLibrary();
		at('/catalog/libraries/lib-personal', { library: 'lib-personal' });
		const { unmount } = render(LibraryPage);
		expect(screen.getByText('New books are added to this library by default.')).toBeInTheDocument();
		expect(
			screen.getByText(
				'You cannot leave your default library. Create another library and make it your default first.'
			)
		).toBeInTheDocument();
		expect(screen.getByRole('button', { name: 'Leave library…' })).toBeDisabled();
		unmount();
		twoLibraries();
		render(LibraryPage);
		expect(
			screen.getByText(
				'You cannot leave your default library. Make another library your default first.'
			)
		).toBeInTheDocument();
	});

	/** The sample, with an "Office" of the reader's alone holding two books,
	 *  one of them (Middlemarch) in no other library. */
	function withOffice() {
		const d = twoLibraries();
		addLibrary(d, 'office', 'Office');
		d.books.set('mm', { ...d.books.get('mm')!, library_ids: ['office'] });
		d.books.set('pir', {
			...d.books.get('pir')!,
			library_ids: ['house', 'lib-personal', 'office']
		});
		return useLibrary(d);
	}

	it('LIB-05 leaving: copy all the books first, or none (saying how many would be lost)', async () => {
		withOffice();
		at('/catalog/libraries/office', { library: 'office' });
		const fetch = mockApi({ 'POST /libraries/office/leave': { moved: 0, removed: 1 } });
		render(LibraryPage);
		expect(
			screen.getByText(
				'You are the sole owner of this library, so it will be deleted when you leave. This action cannot be undone.'
			)
		).toBeInTheDocument();
		await userEvent.click(screen.getByRole('button', { name: 'Leave library…' }));
		const dialog = screen.getByRole('dialog', { name: 'Leave Office?' });
		expect(dialog).toHaveTextContent(
			'To avoid losing data, you may copy all your books to another library before you leave. Would you like to do that?'
		);
		expect(within(dialog).getByRole('radio', { name: 'Copy all my books' })).toBeChecked();
		const into = within(dialog).getByLabelText('Library to copy them to');
		expect(into).toHaveDisplayValue('Personal Library (default)');
		const none = within(dialog).getByRole('radio', { name: /^Don't copy any books/ });
		expect(dialog).toHaveTextContent('1 book will be lost from your catalog');
		await userEvent.click(none);
		expect(into).toBeDisabled();
		await userEvent.click(within(dialog).getByRole('button', { name: 'Leave library' }));
		expect(body(fetch, '/libraries/office/leave')).toEqual({ books: 'none' });
		expect(toasts.current?.message).toBe('Left Office: 1 gone from your catalog');
		expect(nav.goto).toHaveBeenCalledWith('/catalog/libraries');
	});

	it('LIB-05 copying out of a library of one’s own brings the owned copies too', async () => {
		withOffice();
		at('/catalog/libraries/office', { library: 'office' });
		const fetch = mockApi({ 'POST /libraries/office/leave': { moved: 2, removed: 0 } });
		render(LibraryPage);
		await userEvent.click(screen.getByRole('button', { name: 'Leave library…' }));
		const dialog = screen.getByRole('dialog', { name: 'Leave Office?' });
		await userEvent.selectOptions(
			within(dialog).getByLabelText('Library to copy them to'),
			'house'
		);
		await userEvent.click(within(dialog).getByRole('button', { name: 'Leave library' }));
		expect(body(fetch, '/libraries/office/leave')).toEqual({ into: 'house', books: 'with_copies' });
		expect(toasts.current?.message).toBe('Left Office: 2 books copied to Household');
	});

	it('LIB-05 copying out of a shared library leaves the owned copies with the others', async () => {
		twoLibraries();
		at('/catalog/libraries/house', { library: 'house' });
		const fetch = mockApi({ 'POST /libraries/house/leave': { moved: 2, removed: 0 } });
		render(LibraryPage);
		expect(screen.queryByText(/sole owner/)).toBeNull();
		await userEvent.click(screen.getByRole('button', { name: 'Leave library…' }));
		const dialog = screen.getByRole('dialog', { name: 'Leave Household?' });
		await userEvent.click(within(dialog).getByRole('button', { name: 'Leave library' }));
		expect(body(fetch, '/libraries/house/leave')).toEqual({ into: 'lib-personal', books: 'all' });
	});

	it('LIB-05 leaving an empty library just asks: nothing to copy', async () => {
		const d = sampleLibrary();
		addLibrary(d, 'office', 'Office');
		useLibrary(d);
		at('/catalog/libraries/office', { library: 'office' });
		const fetch = mockApi({ 'POST /libraries/office/leave': { moved: 0, removed: 0 } });
		render(LibraryPage);
		await userEvent.click(screen.getByRole('button', { name: 'Leave library…' }));
		const dialog = screen.getByRole('dialog', { name: 'Leave Office?' });
		expect(within(dialog).queryByRole('radio')).toBeNull();
		expect(within(dialog).queryByRole('combobox')).toBeNull();
		expect(
			within(dialog)
				.getAllByRole('button')
				.map((b) => b.textContent)
		).toEqual(['Cancel', 'Leave library']);
		await userEvent.click(within(dialog).getByRole('button', { name: 'Leave library' }));
		expect(body(fetch, '/libraries/office/leave')).toEqual({ books: 'none' });
		expect(toasts.current?.message).toBe('Left Office');
	});

	const inv = (over: object = {}) => ({
		id: 'i1',
		note: 'Priya',
		token: 'tok1',
		state: 'pending',
		created_by: 'R. Reader',
		created_at: 0,
		expires_at: Date.now() + 6.5 * 24 * 60 * 60 * 1000,
		answered_by: null,
		answered_at: null,
		...over
	});

	it('LIB-08 invites: a link per note, copied when made; pending ones can be copied again or revoked', async () => {
		twoLibraries();
		at('/catalog/libraries/house', { library: 'house' });
		let list: object[] = [
			inv({
				id: 'i0',
				note: 'Mum',
				token: 'tok0',
				state: 'accepted',
				answered_by: 'Mum',
				answered_at: Date.UTC(2026, 10, 20)
			})
		];
		const writeText = vi.fn().mockResolvedValue(undefined);
		vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } });
		const fetch = mockApi({
			'GET /libraries/house/invites': () => list,
			'POST /libraries/house/invites': (b: { note: string }) => {
				const made = inv({ note: b.note });
				list = [made, ...list];
				return made;
			},
			'POST /libraries/house/invites/i1/revoke': () => {
				list = list.map((i) =>
					(i as { id: string }).id === 'i1'
						? { ...i, state: 'revoked', answered_at: Date.UTC(2026, 10, 29) }
						: i
				);
				return { ok: true };
			}
		});
		render(LibraryPage);
		const section = screen.getByRole('heading', { name: 'Invites' }).parentElement!;
		expect(await within(section).findByText('Mum')).toBeInTheDocument();
		expect(section).toHaveTextContent('Accepted by Mum · Nov 20, 2026');
		const make = within(section).getByRole('button', { name: 'Create invite link' });
		expect(make).toBeDisabled();
		await userEvent.type(within(section).getByLabelText('Who is it for?'), 'Priya');
		await userEvent.click(make);
		expect(body(fetch, '/libraries/house/invites')).toEqual({ note: 'Priya' });
		expect(writeText).toHaveBeenCalledWith(`${location.origin}/join/tok1`);
		expect(toasts.current?.message).toBe('Copied the invite link for Priya');
		const card = (await within(section).findByText('Priya')).closest<HTMLElement>('.card')!;
		expect(card).toHaveTextContent('Pending');
		expect(card).toHaveTextContent('Expires in 6 days · by R. Reader');
		expect(card).toHaveTextContent(`${location.origin}/join/tok1`);
		await userEvent.click(within(card).getByRole('button', { name: 'Copy link' }));
		expect(writeText).toHaveBeenCalledTimes(2);
		await userEvent.click(within(card).getByRole('button', { name: 'Revoke' }));
		expect(toasts.current?.message).toBe('Revoked the invite for Priya');
		await vi.waitFor(() =>
			expect(within(section).getByText('Priya').closest('.card')).toHaveTextContent(
				'Revoked · Nov 29, 2026'
			)
		);
		expect(within(section).queryByRole('button', { name: 'Revoke' })).toBeNull();
	});

	it('LIB-08 sharing the default library asks first', async () => {
		useLibrary();
		at('/catalog/libraries/lib-personal', { library: 'lib-personal' });
		const fetch = mockApi({
			'GET /libraries/lib-personal/invites': [],
			'POST /libraries/lib-personal/invites': inv({ note: 'Priya' })
		});
		vi.stubGlobal('navigator', {
			...navigator,
			clipboard: { writeText: vi.fn().mockResolvedValue(undefined) }
		});
		render(LibraryPage);
		await userEvent.type(screen.getByLabelText('Who is it for?'), 'Priya');
		await userEvent.click(screen.getByRole('button', { name: 'Create invite link' }));
		let ask = screen.getByRole('dialog', { name: 'Share your default library?' });
		expect(ask).toHaveTextContent(
			'This is your default library. Books may be copied here without your action and shared with its co-owners, for instance, a book you’ve read or noted, if a co-owner removes it from another library you share.'
		);
		await userEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
		expect(fetch.mock.calls.some(([, i]) => i?.method === 'POST')).toBe(false);
		await userEvent.click(screen.getByRole('button', { name: 'Create invite link' }));
		ask = screen.getByRole('dialog', { name: 'Share your default library?' });
		await userEvent.click(within(ask).getByRole('button', { name: 'Create invite link' }));
		expect(body(fetch, '/libraries/lib-personal/invites')).toEqual({ note: 'Priya' });
	});

	it('LIB-06 Settings › Account sets the default library', async () => {
		twoLibraries();
		at('/settings/account');
		const fetch = mockApi({ 'PATCH /libraries/house': {} });
		render(Account);
		const field = screen.getByLabelText('New books go to');
		expect(screen.queryByText(/Saved as soon/)).toBeNull();
		expect(field).toHaveDisplayValue('Personal Library');
		// Asked first; Cancel puts the choice back.
		await userEvent.selectOptions(field, 'house');
		let ask = screen.getByRole('dialog', { name: 'Make Household your default library?' });
		expect(ask).toHaveTextContent(DW);
		await userEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
		expect(field).toHaveDisplayValue('Personal Library');
		expect(fetch.mock.calls.some(([, i]) => i?.method === 'PATCH')).toBe(false);
		await userEvent.selectOptions(field, 'house');
		ask = screen.getByRole('dialog', { name: 'Make Household your default library?' });
		await userEvent.click(within(ask).getByRole('button', { name: 'Make default' }));
		expect(body(fetch, '/libraries/house')).toEqual({ default: true });
		expect(toasts.current?.message).toBe('Household is your default library');
	});
});
