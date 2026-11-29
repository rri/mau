// The reader's libraries, as the last sync listed them (see the server's
// libraries.rs). A book is always in one or more of them.

import type { LibraryRow } from './api/generated/LibraryRow.ts';
import type { Data } from './sync/apply.ts';

/** The reader's libraries, oldest first. */
export function librariesOf(d: Data): LibraryRow[] {
	return [...d.libraries.values()].sort(
		(a, b) => a.created_at - b.created_at || a.id.localeCompare(b.id)
	);
}

/** Where new books go. */
export function defaultLibrary(d: Data): LibraryRow | undefined {
	const all = librariesOf(d);
	return all.find((l) => l.default) ?? all[0];
}

/** The other owners' display names (none: the reader's alone). */
export function coOwners(l: LibraryRow): string[] {
	return l.owners.filter((o) => !o.me).map((o) => o.display_name);
}

/** "with Priya", "with Priya and Sam", "with Priya, Sam and Lee". */
export function withWhom(l: LibraryRow): string {
	const names = coOwners(l);
	if (!names.length) return '';
	if (names.length === 1) return `with ${names[0]}`;
	return `with ${names.slice(0, -1).join(', ')} and ${names.at(-1)}`;
}

/** A library's name, and who it's shared with, as plain text. */
export function libraryLabel(l: LibraryRow): string {
	const w = withWhom(l);
	return w ? `${l.name} (${w})` : l.name;
}

/** The libraries a book is in, by name, in the reader's order. */
export function booksLibraries(d: Data, ids: readonly string[]): LibraryRow[] {
	return librariesOf(d).filter((l) => ids.includes(l.id));
}
