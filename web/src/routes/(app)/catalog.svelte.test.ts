// Catalog (spec §5): every book in the reader's libraries, filtered, sorted, as a list or grid.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import Catalog from './catalog/+page.svelte';
import { emptyData } from '#lib/sync/apply.ts';
import {
	addBook,
	addLibrary,
	freezeTime,
	sampleLibrary,
	signIn,
	useLibrary
} from '../../test/fixtures.ts';
import { library } from '#lib/library.svelte.ts';
import { toasts } from '#lib/toast.svelte.ts';

const titles = () =>
	screen
		.getAllByRole('link')
		.filter((a) => /^\/catalog\/(?!libraries)/.test(a.getAttribute('href') ?? ''))
		.map((a) => a.querySelector('.title, .t')?.textContent);

/** Opens the filters panel (shut to start). */
const openFilters = () => userEvent.click(screen.getByRole('button', { name: /^Filters/ }));

beforeEach(() => {
	freezeTime();
	signIn();
});

describe('Catalog', () => {
	it('CAT-01 lists every book, most recently added first, with state, tags, and ownership', async () => {
		useLibrary();
		render(Catalog);
		expect(screen.getByText('5 books')).toBeInTheDocument();
		expect(titles()).toEqual([
			'Station Eleven',
			'The Left Hand of Darkness',
			'Middlemarch',
			'The Brothers Karamazov',
			'Piranesi'
		]);
		const item = (t: string) => screen.getByText(t, { selector: '.title' }).closest('a')!;
		expect(item('The Left Hand of Darkness')).toHaveTextContent(
			'Currently Reading · page 140 of 304'
		);
		expect(item('The Left Hand of Darkness')).toHaveTextContent('#classics#sci-fi');
		expect(
			within(item('The Left Hand of Darkness')).getByTitle('You own a copy')
		).toBeInTheDocument();
		expect(item('Piranesi')).toHaveTextContent('Read · Oct 28, 2026');
		expect(item('The Brothers Karamazov')).toHaveTextContent('Shelved · page 310 of 796');
		// Every row names its libraries, even with just the one.
		expect(item('Station Eleven')).toHaveTextContent(/Shelved#book club Personal Library$/);
		// An icon (a library building), named for screen readers.
		expect(screen.getByRole('link', { name: 'Libraries' })).toHaveAttribute(
			'href',
			'/catalog/libraries'
		);
		// One library: no library filter (nothing to filter).
		await openFilters();
		expect(screen.queryByRole('button', { name: 'Libraries: All libraries' })).toBeNull();
		expect(within(item('Middlemarch')).queryByTitle('You own a copy')).toBeNull();
	});

	it('CAT-02 filters sit in a panel; state, Owned only, and tags combine; each in use shows, removable', async () => {
		useLibrary();
		render(Catalog);
		expect(screen.queryByRole('button', { name: 'Currently Reading' })).toBeNull();
		const filters = screen.getByRole('button', { name: 'Filters' });
		expect(filters).toHaveAttribute('aria-expanded', 'false');
		await openFilters();
		expect(filters).toHaveAttribute('aria-expanded', 'true');
		const chip = (n: string) => screen.getByRole('button', { name: n });
		expect(chip('Currently Reading')).toHaveAttribute('aria-pressed', 'true');
		await userEvent.click(chip('Shelved'));
		await userEvent.click(chip('Read'));
		expect(titles()).toEqual(['The Left Hand of Darkness', 'Middlemarch']);
		expect(screen.getByText('2 of 5 books')).toBeInTheDocument();
		await userEvent.click(screen.getByLabelText('Owned only'));
		expect(titles()).toEqual(['The Left Hand of Darkness']);
		// What's in use, under the search, each removable; the button counts them.
		const inUse = screen.getByRole('group', { name: 'Filters in use' });
		expect(
			within(inUse)
				.getAllByRole('button')
				.map((b) => b.textContent)
		).toEqual(['Currently Reading×', 'Owned×', 'Clear filters']);
		expect(screen.getByRole('button', { name: 'Filters, 2 on' })).toBeInTheDocument();
		await userEvent.click(within(inUse).getByRole('button', { name: 'Remove filter Owned' }));
		expect(titles()).toEqual(['The Left Hand of Darkness', 'Middlemarch']);
		await userEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
		expect(titles()).toHaveLength(5);
		expect(screen.queryByRole('group', { name: 'Filters in use' })).toBeNull();
		await userEvent.click(
			within(screen.getByRole('group', { name: 'Tags' })).getByRole('button', { name: 'classics' })
		);
		expect(titles()).toEqual(['The Left Hand of Darkness', 'Middlemarch']);
		await userEvent.click(screen.getByRole('button', { name: 'sci-fi' }));
		expect(titles()).toEqual(['The Left Hand of Darkness']);
		// Closing the panel keeps the filters.
		await userEvent.click(screen.getByRole('button', { name: 'Filters, 2 on' }));
		expect(titles()).toEqual(['The Left Hand of Darkness']);
		await userEvent.click(screen.getByRole('button', { name: 'Remove filter #sci-fi' }));
		expect(titles()).toEqual(['The Left Hand of Darkness', 'Middlemarch']);
	});

	it('CAT-03 tags are listed alphabetically', async () => {
		useLibrary();
		render(Catalog);
		await openFilters();
		const tags = within(screen.getByRole('group', { name: 'Tags' })).getAllByRole('button');
		expect(tags.map((t) => t.textContent)).toEqual(['book club', 'classics', 'fantasy', 'sci-fi']);
	});

	it('CAT-04 search matches title or author', async () => {
		useLibrary();
		render(Catalog);
		await userEvent.type(screen.getByRole('searchbox', { name: 'Search your catalog' }), 'clarke');
		expect(titles()).toEqual(['Piranesi']);
		expect(screen.getByText('1 of 5 books')).toBeInTheDocument();
	});

	it('CAT-05 with no state chosen, it asks for one; with no match, it says so', async () => {
		useLibrary();
		render(Catalog);
		await openFilters();
		for (const n of ['Currently Reading', 'Shelved', 'Read'])
			await userEvent.click(screen.getByRole('button', { name: n }));
		expect(
			screen.getByText('Select Currently Reading, Shelved, or Read to see books.')
		).toBeInTheDocument();
		await userEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
		await userEvent.type(screen.getByRole('searchbox'), 'zzz');
		expect(screen.getByText('No books match these filters.')).toBeInTheDocument();
	});

	it('CAT-06 sorts by title (ignoring articles), author surname, or recently finished; remembered', async () => {
		useLibrary();
		render(Catalog);
		const sort = screen.getByLabelText('Sort');
		await userEvent.selectOptions(sort, 'title');
		expect(titles()).toEqual([
			'The Brothers Karamazov',
			'The Left Hand of Darkness',
			'Middlemarch',
			'Piranesi',
			'Station Eleven'
		]);
		await userEvent.selectOptions(sort, 'author');
		expect(titles()).toEqual([
			'Piranesi',
			'The Brothers Karamazov',
			'Middlemarch',
			'The Left Hand of Darkness',
			'Station Eleven'
		]);
		await userEvent.selectOptions(sort, 'finished');
		expect(titles()[0]).toBe('Piranesi');
		expect(localStorage.getItem('mau.catalog.sort')).toBe('finished');
	});

	it('CAT-07 the grid shows covers with state and owned badges, and a hidden description', async () => {
		useLibrary();
		render(Catalog);
		await userEvent.click(screen.getByRole('button', { name: 'Grid layout' }));
		expect(localStorage.getItem('mau.catalog.layout')).toBe('grid');
		const tile = (t: string) => screen.getByText(t, { selector: '.t' }).closest('a')!;
		expect(tile('Piranesi')).toHaveAccessibleName('Piranesi , Susanna Clarke, read, owned');
		// Finished: the word, not a tick (ticks mean chosen).
		expect(tile('Piranesi').querySelector('.badge.read')).toHaveTextContent('Read');
		expect(within(tile('Middlemarch')).getByTitle('Currently Reading')).toBeInTheDocument();
		expect(tile('Station Eleven')).toHaveAccessibleName('Station Eleven , Emily St. John Mandel');
		// The progress strip is there for every tile (so titles line up), empty when not reading.
		expect(tile('Station Eleven').querySelector('.mini.none')).not.toBeNull();
		expect(tile('Middlemarch').querySelector('.mini span')).toHaveStyle('width: 34%');
	});

	it('CAT-08 an empty catalog offers to add a book; Add is always in the header', () => {
		useLibrary(emptyData());
		render(Catalog);
		expect(screen.getByText('Your catalog is empty.')).toBeInTheDocument();
		expect(
			screen.getAllByRole('link', { name: 'Add a book' }).map((a) => a.getAttribute('href'))
		).toEqual(['/add', '/add']);
	});
	it('CAT-09 a long catalog draws 60 books at a time; counts, search, and sort cover them all', async () => {
		const d = emptyData();
		for (let i = 1; i <= 130; i++)
			addBook(d, {
				id: `b${i}`,
				title: `Book ${String(i).padStart(3, '0')}`,
				author: 'Ann Author',
				added: `2026-0${1 + Math.floor(i / 20)}-${String(1 + (i % 20)).padStart(2, '0')}`
			});
		useLibrary(d);
		render(Catalog);
		expect(screen.getByText('130 books')).toBeInTheDocument();
		expect(titles()).toHaveLength(60);
		await userEvent.click(screen.getByRole('button', { name: 'Show 60 more' }));
		expect(titles()).toHaveLength(120);
		await userEvent.click(screen.getByRole('button', { name: 'Show 10 more' }));
		expect(titles()).toHaveLength(130);
		expect(screen.queryByRole('button', { name: /^Show \d+ more$/ })).toBeNull();

		// Search finds books that weren't drawn yet, and starts again from the top.
		await userEvent.type(screen.getByLabelText('Search your catalog'), 'Book 00');
		expect(screen.getByText('9 of 130 books')).toBeInTheDocument();
		await userEvent.clear(screen.getByLabelText('Search your catalog'));
		expect(titles()).toHaveLength(60);
		await userEvent.selectOptions(screen.getByLabelText('Sort'), 'title');
		expect(titles().slice(0, 2)).toEqual(['Book 001', 'Book 002']);
		expect(titles().at(-1)).toBe('Book 060');
	});

	it('CAT-01 a percent reading shows its percent', () => {
		const d = emptyData();
		addBook(d, {
			id: 'p',
			title: 'Percent Book',
			author: 'P. Author',
			active: true,
			reading: { pos: 42, total: 100, started: '2026-11-01', unit: 'percent' }
		});
		useLibrary(d);
		render(Catalog);
		expect(screen.getByText('Percent Book', { selector: '.title' }).closest('a')).toHaveTextContent(
			'Currently Reading · 42%'
		);
	});

	it('CAT-01 a read book without a known date just says Read', () => {
		const d = emptyData();
		addBook(d, { id: 'u', title: 'Undated Book', author: 'U. Author', finished: ['0000-01-01'] });
		useLibrary(d);
		render(Catalog);
		const row = screen.getByText('Undated Book', { selector: '.title' }).closest('a')!;
		expect(row.querySelector('.st')).toHaveTextContent(/^\s*Read\s*$/);
	});

	it('CAT-10 with two libraries, a dropdown filters by library; rows name each one', async () => {
		const d = sampleLibrary();
		addLibrary(d, 'house', 'Household', { others: ['Priya'] });
		d.books.set('pir', { ...d.books.get('pir')!, library_ids: ['house', 'lib-personal'] });
		d.books.set('se', { ...d.books.get('se')!, library_ids: ['house'] });
		useLibrary(d);
		render(Catalog);
		await openFilters();
		const dropdown = screen.getByRole('button', { name: 'Libraries: All libraries' });
		expect(dropdown).toHaveAttribute('aria-expanded', 'false');
		await userEvent.click(dropdown);
		const list = screen.getByRole('group', { name: 'Libraries' });
		// A shared library says so.
		expect(
			within(list)
				.getByRole('checkbox', { name: /Household/ })
				.closest('label')
		).toHaveTextContent('Householdwith Priya');
		await userEvent.click(within(list).getByRole('checkbox', { name: /Personal Library/ }));
		expect(screen.getByRole('button', { name: 'Libraries: Household' })).toBeInTheDocument();
		expect(titles()).toEqual(['Station Eleven', 'Piranesi']);
		expect(screen.getByText('2 of 5 books')).toBeInTheDocument();
		const piranesi = screen.getByText('Piranesi', { selector: '.title' }).closest('a')!;
		expect(piranesi).toHaveTextContent('Personal Library · Household');
		await userEvent.keyboard('{Escape}');
		expect(screen.queryByRole('group', { name: 'Libraries' })).toBeNull();
		await userEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
		expect(titles()).toHaveLength(5);
	});

	it('CAT-11 every book has a checkbox; the head one chooses all or none; chosen books’ libraries change in the Libraries picker', async () => {
		const d = sampleLibrary();
		addLibrary(d, 'office', 'Office');
		d.books.set('se', { ...d.books.get('se')!, library_ids: ['lib-personal', 'office'] });
		useLibrary(d);
		const commit = vi.spyOn(library, 'commit');
		render(Catalog);
		const picker = () => screen.getByRole('button', { name: /^File in…/ });
		expect(picker()).toBeDisabled();
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose Piranesi' }));
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose Station Eleven' }));
		expect(screen.getByText('2 chosen')).toBeInTheDocument();
		const head = screen.getByRole('checkbox', { name: 'Clear the choice' }) as HTMLInputElement;
		expect(head.indeterminate).toBe(true);
		// Both are in the Personal Library; one of them is in Office.
		expect(picker()).toHaveAccessibleName('File in… (in Personal Library, Office)');
		await userEvent.click(picker());
		const list = screen.getByRole('group', { name: 'Libraries' });
		const box = (n: RegExp) => within(list).getByRole('checkbox', { name: n }) as HTMLInputElement;
		expect(box(/Personal Library/)).toBeChecked();
		expect(box(/Office/).indeterminate).toBe(true);
		await userEvent.click(box(/Office/));
		expect(commit).toHaveBeenLastCalledWith([
			{ type: 'library.add', book_id: 'pir', library_id: 'office' }
		]);
		expect(toasts.current?.message).toBe('Added 1 book to Office');
		expect(box(/Office/)).toBeChecked();
		expect(screen.getByText('Piranesi', { selector: '.title' }).closest('li')).toHaveClass('flash');
		await userEvent.click(box(/Office/));
		expect(commit).toHaveBeenLastCalledWith([
			{ type: 'library.remove', book_id: 'pir', library_id: 'office' },
			{ type: 'library.remove', book_id: 'se', library_id: 'office' }
		]);
		expect(toasts.current?.message).toBe('Removed 2 books from Office');
		// Out of the Personal Library: both are only there now, so they're
		// named first; Cancel changes nothing.
		await userEvent.click(box(/Personal Library/));
		const dialog = screen.getByRole('dialog', { name: 'Remove books from your catalog?' });
		expect(dialog).toHaveTextContent(
			'Removing these books from all libraries permanently deletes their readings, ratings, notes, copies and tags. Proceed?'
		);
		expect(
			within(dialog)
				.getAllByRole('listitem')
				.map((li) => li.textContent)
		).toEqual(['Piranesi', 'Station Eleven']);
		await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));
		expect(library.view.books.get('pir')!.library_ids).toEqual(['lib-personal']);
		// The head checkbox: clear, then all.
		await userEvent.click(screen.getByRole('checkbox', { name: 'Clear the choice' }));
		expect(screen.getByText('5 books')).toBeInTheDocument();
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose all 5' }));
		expect(screen.getByText('5 chosen')).toBeInTheDocument();
		// A new filter starts afresh.
		await userEvent.type(screen.getByRole('searchbox'), 'pir');
		expect(screen.getByText('1 of 5 books')).toBeInTheDocument();
	});

	it('CAT-11 a long list of books leaving the catalog shows its first and last five', async () => {
		const d = emptyData();
		addLibrary(d, 'lib-personal', 'Personal Library', { isDefault: true });
		const n = (i: number) => `Book ${String(i).padStart(2, '0')}`;
		for (let i = 1; i <= 14; i++) addBook(d, { id: `b${i}`, title: n(i), author: 'A. Author' });
		useLibrary(d);
		render(Catalog);
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose all 14' }));
		await userEvent.click(screen.getByRole('button', { name: /^File in…/ }));
		await userEvent.click(screen.getByRole('checkbox', { name: /Personal Library/ }));
		const dialog = screen.getByRole('dialog', { name: 'Remove books from your catalog?' });
		const items = within(dialog)
			.getAllByRole('listitem')
			.map((li) => li.textContent);
		expect(items).toHaveLength(11);
		expect(items[5]).toBe('… and 4 more books');
		expect(within(dialog).getByRole('button', { name: 'Remove' })).toBeInTheDocument();
		// Every one still goes.
		await userEvent.click(within(dialog).getByRole('button', { name: 'Remove' }));
		expect(screen.queryByRole('dialog')).toBeNull();
		expect([...library.view.books.values()].filter((b) => !b.deleted)).toHaveLength(0);
	});

	it('CAT-11 eleven or fewer are all named', async () => {
		const d = emptyData();
		addLibrary(d, 'lib-personal', 'Personal Library', { isDefault: true });
		for (let i = 1; i <= 11; i++) addBook(d, { id: `b${i}`, title: `Book ${i}`, author: 'A' });
		useLibrary(d);
		render(Catalog);
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose all 11' }));
		await userEvent.click(screen.getByRole('button', { name: /^File in…/ }));
		await userEvent.click(screen.getByRole('checkbox', { name: /Personal Library/ }));
		const dialog = screen.getByRole('dialog', { name: 'Remove books from your catalog?' });
		expect(within(dialog).getAllByRole('listitem')).toHaveLength(11);
		expect(within(dialog).queryByText(/more book/)).toBeNull();
	});

	it('CAT-11 in the grid, each cover has its checkbox', async () => {
		useLibrary();
		render(Catalog);
		await userEvent.click(screen.getByRole('button', { name: 'Grid layout' }));
		await userEvent.click(screen.getByRole('checkbox', { name: 'Choose Piranesi' }));
		expect(screen.getByText('1 chosen')).toBeInTheDocument();
	});
});
