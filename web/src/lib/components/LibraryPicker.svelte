<script lang="ts">
	// Which libraries some books are in, and changing it: a dropdown of the
	// reader's libraries, each ticked when all the books are in it, a dash
	// when some are, empty when none are. Ticking puts the rest in; unticking
	// takes them all out, naming first any book that would leave the catalog
	// (in no other library). Used for one book (its page) or many (the
	// Catalog's chosen books).
	import { library } from '#lib/library.svelte.ts';
	import { bookInfo, plural } from '#lib/derive.ts';
	import { librariesOf } from '#lib/libraries.ts';
	import { modal } from '#lib/modal.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import LibraryName from './LibraryName.svelte';

	let {
		ids,
		disabled = false,
		label,
		onchanged,
		onleft
	}: {
		/** The books (live ones). */
		ids: string[];
		disabled?: boolean;
		/** The button's text (its accessible name adds the libraries). */
		label: string;
		/** Books whose libraries changed (and are still in the catalog). */
		onchanged?: (ids: string[]) => void;
		/** Books that left the catalog. */
		onleft?: (ids: string[]) => void;
	} = $props();

	const libraries = $derived(librariesOf(library.view));
	const libsOf = (id: string) => library.view.books.get(id)?.library_ids ?? [];
	const nameOf = (lid: string) => library.view.libraries.get(lid)?.name ?? 'the library';
	const titleOf = (id: string) => {
		const b = library.view.books.get(id);
		return b ? bookInfo(library.view, b).title : 'A book';
	};

	/** Whether the books are in a library: all, some, or none. */
	function stateOf(lid: string): 'all' | 'some' | 'none' {
		const n = ids.filter((id) => libsOf(id).includes(lid)).length;
		return n && n === ids.length ? 'all' : n ? 'some' : 'none';
	}
	/** Keeps a checkbox showing the state (a click mustn't change it by itself). */
	function tri(el: HTMLInputElement, st: 'all' | 'some' | 'none') {
		const set = (x: 'all' | 'some' | 'none') => {
			el.checked = x === 'all';
			el.indeterminate = x === 'some';
		};
		set(st);
		return { update: set };
	}

	const summary = $derived.by(() => {
		const held = libraries.filter((l) => stateOf(l.id) !== 'none').map((l) => l.name);
		return held.length ? held.join(', ') : 'no library';
	});

	let open = $state(false);
	let root: HTMLElement | undefined = $state();
	let confirm = $state<{ lib: string; ids: string[]; lost: string[] } | null>(null);

	function toggle(e: Event, lid: string) {
		const st = stateOf(lid);
		const el = e.currentTarget as HTMLInputElement;
		el.checked = st === 'all';
		el.indeterminate = st === 'some';
		if (st === 'all') takeOutOf(lid);
		else putIn(lid);
	}
	function putIn(lid: string) {
		const add = ids.filter((id) => !libsOf(id).includes(lid));
		library.commit(add.map((id) => ({ type: 'library.add', book_id: id, library_id: lid })));
		toasts.show(
			ids.length === 1
				? `Added ${titleOf(ids[0])} to ${nameOf(lid)}`
				: `Added ${plural(add.length, 'book', 'books')} to ${nameOf(lid)}`
		);
		onchanged?.(add);
	}
	function takeOutOf(lid: string) {
		const out = [...ids];
		// Books in no other library leave the catalog: name them first.
		const lost = out.filter((id) => libsOf(id).length === 1);
		if (lost.length) {
			open = false;
			confirm = { lib: lid, ids: out, lost };
		} else remove(lid, out, []);
	}
	function remove(lid: string, out: string[], lost: string[]) {
		const one = out.length === 1 ? titleOf(out[0]) : '';
		if (out.length)
			library.commit(out.map((id) => ({ type: 'library.remove', book_id: id, library_id: lid })));
		toasts.show(
			(one
				? `Removed ${one} from ${nameOf(lid)}`
				: `Removed ${plural(out.length, 'book', 'books')} from ${nameOf(lid)}`) +
				(lost.length && !one ? `; ${lost.length} left your catalog` : '')
		);
		confirm = null;
		const kept = out.filter((id) => !lost.includes(id));
		if (kept.length) onchanged?.(kept);
		if (lost.length) onleft?.(lost);
	}

	/** A long list shows its first and last few, saying how many between. */
	const EDGE = 5;
	function abridged(ids: string[]) {
		if (ids.length <= EDGE * 2 + 1) return { head: ids, more: 0, tail: [] as string[] };
		return {
			head: ids.slice(0, EDGE),
			more: ids.length - EDGE * 2,
			tail: ids.slice(-EDGE)
		};
	}

	function onWindowClick(e: MouseEvent) {
		if (open && root && !root.contains(e.target as Node)) open = false;
	}
	function onKey(e: KeyboardEvent) {
		if (open && e.key === 'Escape') {
			e.stopPropagation();
			open = false;
			root?.querySelector('button')?.focus();
		}
	}
</script>

<svelte:window onclick={onWindowClick} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="lp" bind:this={root} onkeydown={onKey}>
	<button
		type="button"
		class="trigger"
		{disabled}
		aria-haspopup="true"
		aria-expanded={open}
		aria-label={disabled ? `${label} (choose books first)` : `${label} (in ${summary})`}
		onclick={() => (open = !open)}
		><span>{label}</span><svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"
			><path
				d="M3 4.5l3 3 3-3"
				fill="none"
				stroke="currentColor"
				stroke-width="1.6"
				stroke-linecap="round"
			/></svg
		></button
	>
	{#if open && !disabled}
		<div class="pop" role="group" aria-label="Libraries">
			{#each libraries as l (l.id)}
				<label class="opt"
					><input
						type="checkbox"
						use:tri={stateOf(l.id)}
						onchange={(e) => toggle(e, l.id)}
					/><LibraryName library={l} /></label
				>
			{/each}
			<a class="manage" href="/catalog/libraries">Manage libraries</a>
		</div>
	{/if}
</div>

{#if confirm}
	{@const keep = confirm.ids.filter((id) => !confirm!.lost.includes(id))}
	{@const one = confirm.lost.length === 1}
	{@const shown = abridged(confirm.lost)}
	<div class="dialog-back" role="presentation">
		<div
			class="dialog"
			role="dialog"
			aria-modal="true"
			aria-labelledby="lp-h"
			use:modal={() => (confirm = null)}
		>
			<h3 id="lp-h">
				{one ? 'Remove this book from your catalog?' : 'Remove books from your catalog?'}
			</h3>
			<p>
				{one ? 'Removing this book' : 'Removing these books'} from all libraries permanently deletes {one
					? 'its readings, rating'
					: 'their readings, ratings'}, notes, copies and tags. Proceed?
			</p>
			<ul class="lost">
				{#each shown.head as id (id)}<li>{titleOf(id)}</li>{/each}
				{#if shown.more}<li class="more">
						… and {plural(shown.more, 'more book', 'more books')}
					</li>{/if}
				{#each shown.tail as id (id)}<li>{titleOf(id)}</li>{/each}
			</ul>
			<div class="row-end">
				<button class="btn" type="button" onclick={() => (confirm = null)}>Cancel</button>
				{#if keep.length}<button
						class="btn"
						type="button"
						title="Take the other {plural(keep.length, 'book', 'books')} out of {nameOf(
							confirm.lib
						)}, and leave {one ? 'this one' : 'these'} where {one ? 'it is' : 'they are'}"
						onclick={() => remove(confirm!.lib, keep, [])}
						>{one ? 'Skip this book' : 'Skip these'}</button
					>{/if}
				<button
					class="btn danger"
					type="button"
					onclick={() => remove(confirm!.lib, confirm!.ids, confirm!.lost)}>Remove</button
				>
			</div>
		</div>
	</div>
{/if}

<style>
	.lp {
		position: relative;
		display: inline-block;
	}
	.trigger {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 32px;
		padding: 0 10px 0 12px;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--surface);
		color: inherit;
		font: inherit;
		font-size: 14px;
		cursor: pointer;
	}
	.trigger:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.trigger span {
		max-width: 18em;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.pop {
		position: absolute;
		z-index: 5;
		top: calc(100% + 4px);
		left: 0;
		min-width: 220px;
		padding: 6px;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--surface);
		box-shadow: 0 8px 24px rgb(0 0 0 / 0.12);
	}
	.opt {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 7px 8px;
		border-radius: 6px;
		font-size: 14px;
		cursor: pointer;
	}
	@media (hover: hover) {
		.opt:hover {
			background: var(--bg);
		}
	}
	.opt input {
		width: 16px;
		height: 16px;
	}
	.manage {
		display: block;
		margin-top: 4px;
		padding: 7px 8px;
		border-top: 1px solid var(--line);
		font-size: 13px;
		color: var(--accent);
		text-decoration: none;
	}
	.lost {
		margin: 0 0 12px;
		padding-left: 1.2em;
		font-weight: 500;
	}
	.lost .more {
		list-style: none;
		color: var(--muted);
		font-weight: 400;
	}
</style>
