<script lang="ts">
	// The catalog: every book in the reader's libraries, in a list or grid.
	import { library } from '#lib/library.svelte.ts';
	import { booksLibraries, librariesOf } from '#lib/libraries.ts';
	import LibraryName from '#lib/components/LibraryName.svelte';
	import MultiSelect from '#lib/components/MultiSelect.svelte';
	import LibraryPicker from '#lib/components/LibraryPicker.svelte';
	import { Pager } from '#lib/paging.svelte.ts';
	import { liveBooks, matchesSearch, type BookInfo, type BookState } from '#lib/derive.ts';
	import { getPref, setPref } from '#lib/prefs.ts';
	import { authorKey, titleKey } from '#lib/sorting.ts';
	import Cover from '#lib/components/Cover.svelte';
	import StateText from '#lib/components/StateText.svelte';
	import LayoutToggle from '#lib/components/LayoutToggle.svelte';
	import Icon from '#lib/components/Icon.svelte';
	import ShowMore from '#lib/components/ShowMore.svelte';

	const LAYOUTS = ['list', 'grid'] as const;
	const SORTS = ['added', 'title', 'author', 'finished'] as const;
	const STATES: { key: BookState; label: string }[] = [
		{ key: 'active', label: 'Currently Reading' },
		{ key: 'inactive', label: 'Shelved' },
		{ key: 'finished', label: 'Read' }
	];

	// Layout and sort are remembered on this device; filters start fresh.
	let layout = $state(getPref('catalog.layout', LAYOUTS, 'list'));
	let sort = $state(getPref('catalog.sort', SORTS, 'added'));
	let states = $state<BookState[]>(['active', 'inactive', 'finished']);
	let ownedOnly = $state(false);
	let tags = $state<string[]>([]);
	let q = $state('');
	/** Libraries turned off in the filter (all on to start). */
	let libsOff = $state<string[]>([]);

	$effect(() => setPref('catalog.layout', layout));
	$effect(() => setPref('catalog.sort', sort));

	// The first page of rows, then more on scrolling; a new search, filter,
	// or sort starts again from the top.
	const pager = new Pager();
	export const snapshot = pager.snapshot;
	$effect(() => {
		void [q, sort, states, ownedOnly, tags, libsOff];
		pager.reset();
	});

	const all = $derived(liveBooks(library.view));
	const libraries = $derived(librariesOf(library.view));
	const allTags = $derived(
		[...new Set(all.flatMap((b) => b.tags))].sort((a, b) => a.localeCompare(b))
	);

	function once(f: (b: BookInfo) => string): (b: BookInfo) => string {
		const seen = new Map<BookInfo, string>();
		return (b) => {
			let v = seen.get(b);
			if (v === undefined) seen.set(b, (v = f(b)));
			return v;
		};
	}

	function finishedOn(b: BookInfo): string {
		return [...b.readings].reverse().find((r) => r.finished_on)?.finished_on ?? '';
	}

	const shown = $derived.by(() => {
		const needle = q.trim().toLocaleLowerCase();
		const list = all.filter(
			(b) =>
				states.includes(b.state) &&
				(!ownedOnly || b.owned) &&
				tags.every((t) => b.tags.includes(t)) &&
				(!libsOff.length || b.book.library_ids.some((l) => !libsOff.includes(l))) &&
				matchesSearch(b, needle)
		);
		const byAdded = (a: BookInfo, b: BookInfo) => b.book.added_at - a.book.added_at;
		// Sort keys are worked out once per book, not on every comparison.
		const title = once((b) => titleKey(b.title));
		const author = once((b) => authorKey(b.authors[0]));
		const finished = once(finishedOn);
		const cmp: Record<(typeof SORTS)[number], (a: BookInfo, b: BookInfo) => number> = {
			added: byAdded,
			title: (a, b) => title(a).localeCompare(title(b)),
			author: (a, b) => author(a).localeCompare(author(b)) || title(a).localeCompare(title(b)),
			finished: (a, b) => finished(b).localeCompare(finished(a)) || byAdded(a, b)
		};
		return list.sort(cmp[sort]);
	});
	const drawn = $derived(shown.slice(0, pager.limit));

	const filtering = $derived(
		states.length !== 3 || ownedOnly || tags.length > 0 || libsOff.length > 0 || q.trim() !== ''
	);

	/** The filters panel: shut to start, like the filters themselves. */
	let filtersOpen = $state(false);
	/** Filters in use, each removable on its own (the chips under the search). */
	const applied = $derived.by(() => {
		const out: { key: string; label: string; clear: () => void }[] = [];
		if (states.length !== 3)
			out.push({
				key: 'states',
				label: states.length
					? STATES.filter((s) => states.includes(s.key))
							.map((s) => s.label)
							.join(', ')
					: 'No reading state',
				clear: () => (states = ['active', 'inactive', 'finished'])
			});
		if (libsOff.length)
			out.push({
				key: 'libs',
				label:
					libraries
						.filter((l) => !libsOff.includes(l.id))
						.map((l) => l.name)
						.join(', ') || 'No library',
				clear: () => (libsOff = [])
			});
		if (ownedOnly) out.push({ key: 'owned', label: 'Owned', clear: () => (ownedOnly = false) });
		for (const t of tags)
			out.push({
				key: 'tag:' + t,
				label: '#' + t,
				clear: () => (tags = tags.filter((x) => x !== t))
			});
		return out;
	});

	function toggle<T>(list: T[], v: T): T[] {
		return list.includes(v) ? list.filter((x) => x !== v) : [...list, v];
	}
	function clear() {
		states = ['active', 'inactive', 'finished'];
		ownedOnly = false;
		tags = [];
		libsOff = [];
		q = '';
	}

	// ---- Chosen books, and which libraries they're in ----------------------
	// A checkbox on every book, one at the head of the list for all of them
	// (like a mail app); choosing any lets the Libraries picker change theirs.
	let picked = $state<string[]>([]);
	$effect(() => {
		// A new search or filter starts afresh: nothing hidden stays chosen.
		void [q, states, ownedOnly, tags, libsOff];
		picked = [];
	});
	function pick(id: string) {
		picked = toggle(picked, id);
	}
	const allState = $derived<'all' | 'some' | 'none'>(
		!picked.length ? 'none' : shown.every((b) => picked.includes(b.book.id)) ? 'all' : 'some'
	);
	/** The head checkbox: chooses every book shown, or clears the choice. */
	function pickAll(e: Event) {
		picked = picked.length ? [] : shown.map((b) => b.book.id);
		const el = e.currentTarget as HTMLInputElement;
		el.checked = !!picked.length;
		el.indeterminate = false;
	}
	function tri(el: HTMLInputElement, st: 'all' | 'some' | 'none') {
		const set = (x: 'all' | 'some' | 'none') => {
			el.checked = x === 'all';
			el.indeterminate = x === 'some';
		};
		set(st);
		return { update: set };
	}

	/** Rows just changed, highlighted for a moment so the change shows. */
	let flashed = $state<string[]>([]);
	let flashTimer: ReturnType<typeof setTimeout> | undefined;
	function flash(ids: string[]) {
		flashed = ids;
		clearTimeout(flashTimer);
		flashTimer = setTimeout(() => (flashed = []), 2500);
	}
</script>

<header class="top-head">
	<h1>Catalog</h1>
	<div class="head-actions">
		<a class="icon" href="/catalog/libraries" aria-label="Libraries" title="Libraries"
			><Icon name="library" size={18} /></a
		>
		<a class="icon add" href="/add" aria-label="Add a book" title="Add a book"
			><Icon name="plus" size={18} /></a
		>
	</div>
</header>

<div class="filters">
	<div class="search-row">
		<input
			class="search"
			type="search"
			bind:value={q}
			placeholder="Search title or author"
			aria-label="Search your catalog"
		/>
		<button
			class="filter-btn"
			type="button"
			aria-expanded={filtersOpen}
			aria-controls="filter-panel"
			aria-label={applied.length ? `Filters, ${applied.length} on` : 'Filters'}
			onclick={() => (filtersOpen = !filtersOpen)}
			><svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"
				><path
					d="M2.5 4h11M4.5 8h7M6.5 12h3"
					fill="none"
					stroke="currentColor"
					stroke-width="1.6"
					stroke-linecap="round"
				/></svg
			><span>Filters</span>{#if applied.length}<span class="count">{applied.length}</span
				>{/if}</button
		>
	</div>
	{#if filtersOpen}
		<div class="panel" id="filter-panel">
			<div class="group">
				<span class="group-label" id="g-state">Reading state</span>
				<div class="chips" role="group" aria-labelledby="g-state">
					{#each STATES as s (s.key)}
						<button
							class="chip"
							type="button"
							aria-pressed={states.includes(s.key)}
							onclick={() => (states = toggle(states, s.key))}>{s.label}</button
						>
					{/each}
				</div>
			</div>
			<div class="group inline">
				{#if libraries.length > 1}
					<MultiSelect
						label="Libraries"
						options={libraries.map((l) => ({ value: l.id, name: l.name }))}
						bind:selected={
							() => libraries.map((l) => l.id).filter((id) => !libsOff.includes(id)),
							(on) => (libsOff = libraries.map((l) => l.id).filter((id) => !on.includes(id)))
						}
						all="All libraries"
						some={(n) => `${n} libraries`}
					>
						{#snippet item(o)}<LibraryName
								library={library.view.libraries.get(o.value)!}
							/>{/snippet}
					</MultiSelect>
				{/if}
				<label class="own"><input type="checkbox" bind:checked={ownedOnly} /> Owned only</label>
			</div>
			{#if allTags.length}
				<div class="group">
					<span class="group-label" id="g-tags">Tags</span>
					<div class="chips wrap" role="group" aria-labelledby="g-tags">
						{#each allTags as t (t)}
							<button
								class="chip tag"
								type="button"
								aria-pressed={tags.includes(t)}
								onclick={() => (tags = toggle(tags, t))}>{t}</button
							>
						{/each}
					</div>
				</div>
			{/if}
		</div>
	{/if}
	{#if applied.length}
		<div class="applied" role="group" aria-label="Filters in use">
			{#each applied as a (a.key)}
				<button class="pill-x" type="button" aria-label="Remove filter {a.label}" onclick={a.clear}
					>{a.label}<span aria-hidden="true">×</span></button
				>
			{/each}
			<button class="link" type="button" onclick={clear}>Clear filters</button>
		</div>
	{/if}
	<div class="bar-row">
		{#if shown.length}<input
				class="pick"
				type="checkbox"
				aria-label={picked.length ? 'Clear the choice' : `Choose all ${shown.length}`}
				use:tri={allState}
				onchange={pickAll}
			/>{/if}
		<span class="count"
			>{picked.length
				? `${picked.length} chosen`
				: filtering
					? `${shown.length} of ${all.length} books`
					: `${all.length} ${all.length === 1 ? 'book' : 'books'}`}</span
		>
		{#if shown.length}<LibraryPicker
				ids={picked}
				disabled={!picked.length}
				label="File in…"
				onchanged={flash}
				onleft={(gone) => (picked = picked.filter((id) => !gone.includes(id)))}
			/>{/if}
		<span class="sort">
			<label for="sort">Sort</label>
			<select id="sort" bind:value={sort}>
				<option value="added">Recently added</option>
				<option value="title">Title</option>
				<option value="author">Author</option>
				<option value="finished">Recently read</option>
			</select>
			<LayoutToggle bind:layout />
		</span>
	</div>
</div>

{#if !library.ready}
	<p class="empty">Loading…</p>
{:else if all.length === 0}
	<div class="empty">
		<p>Your catalog is empty.</p>
		<a class="btn primary" href="/add">Add a book</a>
	</div>
{:else if shown.length === 0}
	<p class="empty">
		{states.length
			? 'No books match these filters.'
			: 'Select Currently Reading, Shelved, or Read to see books.'}
	</p>
{:else if layout === 'list'}
	<ul class="list">
		{#each drawn as b (b.book.id)}
			<li class="row" class:flash={flashed.includes(b.book.id)}>
				<input
					class="pick"
					type="checkbox"
					aria-label="Choose {b.title}"
					checked={picked.includes(b.book.id)}
					onchange={() => pick(b.book.id)}
				/>
				<a class="item" href="/catalog/{b.book.id}">
					<span class="cov"
						><Cover title={b.title} author={b.authors[0] ?? ''} cover={b.cover} /></span
					>
					<span class="info">
						<span class="title">{b.title}</span>
						<span class="author">{b.authors.join(', ')}</span>
						<span class="sub"
							><StateText info={b} />{#each b.tags.slice(0, 2) as t (t)}<span class="tagtxt"
									>#{t}</span
								>{/each}</span
						>
						<span class="libtxt"
							>{booksLibraries(library.view, b.book.library_ids)
								.map((l) => l.name)
								.join(' · ')}</span
						>
					</span>
					{#if b.owned}
						<span class="owned" title="You own a copy"
							><svg width="15" height="15" viewBox="0 0 16 16" aria-label="Owned"
								><g fill="none" stroke="currentColor" stroke-width="1.5"
									><rect x="2" y="2.5" width="3" height="11" rx=".8" /><rect
										x="6.5"
										y="2.5"
										width="3"
										height="11"
										rx=".8"
									/><path d="M11 3.4l2.4-.6 1.6 10.4-2.4.6z" stroke-linejoin="round" /></g
								></svg
							></span
						>
					{/if}
				</a>
			</li>
		{/each}
	</ul>
	{#if shown.length > drawn.length}
		<ShowMore remaining={shown.length - drawn.length} onmore={() => pager.more()} />
	{/if}
{:else}
	<ul class="grid">
		{#each drawn as b (b.book.id)}
			<li class="cell" class:flash={flashed.includes(b.book.id)}>
				<!-- Over the cover's bottom corner (the top ones have badges). -->
				<span class="pick-over"
					><input
						class="pick"
						type="checkbox"
						aria-label="Choose {b.title}"
						checked={picked.includes(b.book.id)}
						onchange={() => pick(b.book.id)}
					/></span
				>
				<a class="tile" href="/catalog/{b.book.id}">
					<span class="art">
						<Cover title={b.title} author={b.authors[0] ?? ''} cover={b.cover} size="m" />
						{#if b.state === 'finished'}<span class="badge tl read" aria-hidden="true">Read</span
							>{/if}
						{#if b.state === 'active'}<span class="badge tl" title="Currently Reading"
								><span class="dot"></span></span
							>{/if}
						{#if b.owned}<span class="badge tr" title="Owned"><Icon name="shelf" size={12} /></span
							>{/if}
					</span>
					<!-- Always there, so titles line up across a row. -->
					<span
						class="mini"
						class:idle={b.state === 'inactive'}
						class:none={!(b.reading && b.state !== 'finished' && b.reading.pos > 0)}
						>{#if b.reading && b.state !== 'finished' && b.reading.pos > 0}<span
								style="width:{Math.round((100 * b.reading.pos) / b.reading.total)}%"
							></span>{/if}</span
					>
					<span class="t">{b.title}</span>
					<span class="sr-only"
						>, {b.authors.join(', ')}{b.state === 'inactive'
							? ''
							: b.state === 'active'
								? ', currently reading'
								: ', read'}{b.owned ? ', owned' : ''}</span
					>
				</a>
			</li>
		{/each}
	</ul>
	{#if shown.length > drawn.length}
		<ShowMore remaining={shown.length - drawn.length} onmore={() => pager.more()} />
	{/if}
{/if}

<style>
	.head-actions {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	li.flash {
		animation: flash 2.5s ease-out;
	}
	@keyframes flash {
		from {
			background: var(--acc-soft, color-mix(in srgb, var(--accent) 18%, transparent));
		}
		to {
			background: transparent;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		li.flash {
			animation: none;
			outline: 2px solid var(--accent);
			outline-offset: -2px;
		}
	}
	.libtxt {
		color: var(--muted);
		font-size: 12.5px;
	}
	/* The checkbox lines up with the one for all at the head (20px in). */
	li.row {
		display: grid;
		grid-template-columns: auto minmax(0, 1fr);
		align-items: center;
		padding-left: 20px;
	}
	li.row .item {
		padding-left: 14px;
	}
	.pick {
		width: 18px;
		height: 18px;
		margin: 0;
		accent-color: var(--accent);
	}
	.bar-row .pick {
		margin-right: 2px;
	}
	.count {
		margin-right: 4px;
	}
	.cell {
		position: relative;
	}
	.pick-over {
		position: absolute;
		z-index: 1;
		top: 0;
		left: 0;
		width: 100%;
		aspect-ratio: 2 / 3;
		pointer-events: none;
	}
	/* Drawn here, not the browser's: one shape on any cover, light or dark.
	   Empty, a white-edged box on a dark translucent backing; chosen, the
	   accent with a white tick. */
	.pick-over .pick {
		position: absolute;
		left: 6px;
		bottom: 6px;
		pointer-events: auto;
		appearance: none;
		width: 22px;
		height: 22px;
		margin: 0;
		border: 2px solid rgb(255 255 255 / 0.92);
		border-radius: 6px;
		background: rgb(0 0 0 / 0.32) center / 14px 14px no-repeat;
		box-shadow: 0 1px 3px rgb(0 0 0 / 0.35);
		cursor: pointer;
		transition:
			background-color 0.12s,
			border-color 0.12s;
	}
	.pick-over .pick:checked {
		border-color: var(--accent);
		background-color: var(--accent);
		background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 14 14'%3E%3Cpath d='M2.5 7.4l2.9 2.9 6.1-6.3' fill='none' stroke='white' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E");
	}
	/* Dark themes' accent is light: the tick in the theme's on-accent. */
	:global(:root[data-theme='dark']) .pick-over .pick:checked {
		background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 14 14'%3E%3Cpath d='M2.5 7.4l2.9 2.9 6.1-6.3' fill='none' stroke='%2306281b' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E");
	}
	@media (prefers-color-scheme: dark) {
		:global(:root:not([data-theme='light'])) .pick-over .pick:checked {
			background-image: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 14 14'%3E%3Cpath d='M2.5 7.4l2.9 2.9 6.1-6.3' fill='none' stroke='%2306281b' stroke-width='2.2' stroke-linecap='round' stroke-linejoin='round'/%3E%3C/svg%3E");
		}
	}
	@media (hover: hover) {
		.pick-over .pick:not(:checked):hover {
			background-color: rgb(0 0 0 / 0.5);
		}
	}
	.pick-over .pick:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	/* High contrast: the system's own checkbox. */
	@media (forced-colors: active) {
		.pick-over .pick {
			appearance: auto;
		}
	}
	.icon {
		width: 38px;
		height: 38px;
		border-radius: 10px;
		border: 1px solid var(--line);
		background: var(--surface);
		display: grid;
		place-items: center;
		cursor: pointer;
		color: var(--ink);
		text-decoration: none;
	}
	.icon.add {
		background: var(--accent);
		border-color: var(--accent);
		color: var(--on-accent);
		font-size: 22px;
	}
	.filters {
		display: grid;
		gap: 8px;
		padding: 0 20px 14px;
		border-bottom: 1px solid var(--line);
	}
	.search {
		width: 100%;
		height: 40px;
		padding: 0 12px 0 36px;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--bg)
			url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' fill='none' stroke='%2395a59e' stroke-width='1.6' stroke-linecap='round'%3E%3Ccircle cx='7' cy='7' r='4.8'/%3E%3Cpath d='M10.6 10.6 14 14'/%3E%3C/svg%3E")
			no-repeat 12px center;
		font-size: 15px;
		transition:
			border-color 0.15s,
			box-shadow 0.15s;
	}
	.search:focus {
		outline: none;
		border-color: var(--accent);
		box-shadow: 0 0 0 3px var(--accent-soft);
	}
	.search-row {
		display: flex;
		gap: 8px;
	}
	.search-row .search {
		flex: 1;
		min-width: 0;
	}
	.filter-btn {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 40px;
		padding: 0 12px;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--surface);
		color: var(--ink);
		font: inherit;
		font-size: 14px;
		cursor: pointer;
	}
	.filter-btn[aria-expanded='true'] {
		border-color: var(--accent);
		color: var(--accent);
	}
	.filter-btn .count {
		min-width: 18px;
		height: 18px;
		padding: 0 5px;
		border-radius: 9px;
		background: var(--accent);
		color: var(--on-accent);
		font-size: 12px;
		line-height: 18px;
		text-align: center;
	}
	.panel {
		display: grid;
		gap: 12px;
		padding: 12px;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--surface);
	}
	.group {
		display: grid;
		gap: 6px;
	}
	.group.inline {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px 16px;
	}
	.group-label {
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--muted);
	}
	.chips.wrap {
		flex-wrap: wrap;
		overflow: visible;
	}
	.applied {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 6px 8px;
	}
	.pill-x {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		padding: 3px 8px 3px 10px;
		border: 0;
		border-radius: 999px;
		background: var(--accent-soft);
		color: var(--ink);
		font: inherit;
		font-size: 13px;
		cursor: pointer;
	}
	.pill-x span {
		color: var(--muted);
		font-size: 15px;
		line-height: 1;
	}
	.chips {
		display: flex;
		gap: 6px;
		overflow-x: auto;
		scrollbar-width: none;
	}
	.chip {
		flex: none;
		padding: 4px 12px;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: var(--surface);
		color: var(--muted);
		font-size: 14px;
		cursor: pointer;
		white-space: nowrap;
	}
	.chip.tag::before {
		content: '#';
		opacity: 0.6;
	}
	.chip[aria-pressed='true'] {
		background: var(--accent);
		border-color: var(--accent);
		color: var(--on-accent);
	}
	.own {
		flex: none;
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 14px;
		cursor: pointer;
	}
	.own input {
		accent-color: var(--accent);
		width: 16px;
		height: 16px;
		margin: 0;
	}
	.bar-row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		font-size: 14px;
		color: var(--muted);
	}
	.sort {
		display: flex;
		gap: 8px;
		align-items: center;
		margin-left: auto;
		white-space: nowrap;
	}
	/* Narrow: the menu says what it sorts by; "Sort" stays for screen readers. */
	@media (max-width: 480px) {
		.sort label {
			position: absolute;
			width: 1px;
			height: 1px;
			overflow: hidden;
			clip-path: inset(50%);
		}
	}
	.sort select {
		border: 1px solid var(--line);
		border-radius: 8px;
		padding: 3px 6px;
		background: var(--surface);
		font-size: 14px;
	}
	.empty {
		display: grid;
		justify-items: center;
		gap: 12px;
		padding: 40px 18px;
		text-align: center;
		color: var(--muted);
	}
	.list {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.item {
		display: grid;
		grid-template-columns: 36px minmax(0, 1fr) auto;
		gap: 14px;
		align-items: center;
		padding: 11px 20px;
		border-bottom: 1px solid var(--line);
		color: var(--ink);
		text-decoration: none;
		min-height: 64px;
	}
	@media (hover: hover) {
		.item:hover {
			background: var(--bg);
		}
	}
	.item:active {
		background: var(--bg);
		opacity: 1;
	}
	.cov {
		width: 36px;
		height: 52px;
	}
	.info {
		display: grid;
		min-width: 0;
	}
	.title {
		font-weight: 600;
		font-size: 15.5px;
		letter-spacing: -0.01em;
		line-height: 1.3;
	}
	.author {
		font-size: 13.5px;
		color: var(--muted);
	}
	.sub {
		display: flex;
		flex-wrap: wrap;
		gap: 2px 8px;
		margin-top: 2px;
		font-size: 12.5px;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.owned {
		color: var(--muted);
	}
	.grid {
		list-style: none;
		margin: 0;
		padding: 16px 20px 24px;
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
		gap: 22px 16px;
	}
	.tile {
		display: grid;
		gap: 6px;
		align-content: start;
		color: var(--ink);
		text-decoration: none;
	}
	.art {
		position: relative;
		aspect-ratio: 2 / 3;
	}
	.badge {
		position: absolute;
		width: 22px;
		height: 22px;
		border-radius: 50%;
		background: var(--surface);
		color: var(--ink);
		display: grid;
		place-items: center;
		box-shadow: 0 1px 3px rgb(0 0 0 / 0.25);
	}
	.badge.tl {
		left: 6px;
		top: 6px;
		color: var(--accent);
	}
	.badge.tr {
		right: 6px;
		top: 6px;
		color: var(--muted);
	}
	/* Finished: a word, not a tick (ticks mean "chosen"). */
	.badge.read {
		width: auto;
		height: 20px;
		padding: 0 7px;
		border-radius: 999px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.02em;
	}
	.dot {
		width: 8px;
		height: 8px;
		border-radius: 50%;
		background: var(--accent);
	}
	.mini {
		height: 3px;
		border-radius: 99px;
		background: var(--line);
		overflow: hidden;
	}
	.mini.none {
		background: none;
	}
	.mini span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.mini.idle span {
		background: var(--muted);
	}
	.t {
		font-weight: 600;
		font-size: 13.5px;
		line-height: 1.3;
		letter-spacing: -0.01em;
		display: -webkit-box;
		-webkit-line-clamp: 2;
		line-clamp: 2;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
</style>
