<script lang="ts">
	// One book: status, rating and notes, tags, copies, and reading activity.
	import { afterNavigate, goto } from '$app/navigation';
	import { page } from '$app/state';
	import { ApiError, post } from '#lib/api/client.ts';
	import type { EditionRow } from '#lib/api/generated/EditionRow.ts';
	import {
		dateReading,
		deleteReading,
		resume,
		startLike,
		startReading,
		today
	} from '#lib/actions.ts';
	import { fmtDate, fmtMonthDay, readingSpan, UNKNOWN_DATE } from '#lib/dates.ts';
	import { bookInfo, eventsOf, liveBooks, pagesOn, plural, progressText } from '#lib/derive.ts';
	import { library } from '#lib/library.svelte.ts';
	import { modal } from '#lib/modal.ts';
	import { uuidv7 } from '#lib/sync/ids.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import { uploadCover } from '#lib/covers.ts';
	import ActivityCalendar from '#lib/components/ActivityCalendar.svelte';
	import Cover from '#lib/components/Cover.svelte';
	import TagInput from '#lib/components/TagInput.svelte';
	import Icon from '#lib/components/Icon.svelte';
	import Breadcrumbs from '#lib/components/Breadcrumbs.svelte';
	import ReadingButtons from '#lib/components/ReadingButtons.svelte';
	import ProgressEditor from '#lib/components/ProgressEditor.svelte';
	import ProgressSlider from '#lib/components/ProgressSlider.svelte';
	import StartForm from '#lib/components/StartForm.svelte';
	import { origin } from '#lib/origin.svelte.ts';
	import { booksLibraries, defaultLibrary } from '#lib/libraries.ts';
	import LibraryPicker from '#lib/components/LibraryPicker.svelte';

	const FORMATS = ['Hardcover', 'Paperback', 'Ebook', 'Audiobook'];

	// The trail starts at the section the reader came from (Home, Reading, or
	// Catalog). Going back to it uses history when we came straight from there,
	// so its scroll position and filters are kept.
	let cameFrom = $state<string | null>(null);
	afterNavigate(({ from }) => (cameFrom = from?.url.pathname ?? null));
	function back(e: MouseEvent) {
		if (cameFrom === origin.section.href) {
			e.preventDefault();
			history.back();
		}
	}

	const id = $derived(page.params.id ?? '');
	const book = $derived(library.view.books.get(id));
	const info = $derived(book && !book.deleted ? bookInfo(library.view, book) : null);
	const r = $derived(info?.reading ?? null);
	const day = $derived.by(() => {
		void library.view;
		return today();
	});

	// ---- Header & details ------------------------------------------------
	const others = $derived(info?.work?.people.filter((p) => p.role !== 'author') ?? []);
	const roleLabel: Record<string, string> = {
		translator: 'Translated by',
		editor: 'Edited by',
		illustrator: 'Illustrated by'
	};

	let menu = $state(false);
	let editing = $state(false);
	let editTitle = $state('');
	let editAuthors = $state('');
	let coverFile = $state<FileList | null>(null);
	let editError = $state('');
	let busy = $state(false);

	function openEdit() {
		if (!info) return;
		menu = false;
		editTitle = info.title;
		editAuthors = info.authors.join(', ');
		editError = '';
		editing = true;
	}

	async function saveEdit(e: SubmitEvent) {
		e.preventDefault();
		if (!info) return;
		busy = true;
		editError = '';
		try {
			const fields: Record<string, unknown> = {};
			const workTitle = info.work?.title ?? '';
			const workAuthors =
				info.work?.people.filter((p) => p.role === 'author').map((p) => p.name) ?? [];
			const t = editTitle.trim();
			const a = editAuthors
				.split(',')
				.map((x) => x.trim())
				.filter(Boolean);
			if (t && t !== info.title) fields.title_override = t === workTitle ? '' : t;
			if (a.join('|') !== info.authors.join('|'))
				fields.authors_override = a.join('|') === workAuthors.join('|') ? [] : a;
			const file = coverFile?.[0];
			if (file) fields.cover_override = await uploadCover(file);
			if (Object.keys(fields).length)
				library.commit([{ type: 'book.set', id: info.book.id, fields }]);
			editing = false;
			coverFile = null;
		} catch (err) {
			editError =
				err instanceof ApiError && err.offline
					? 'Uploading a cover needs a connection.'
					: (err as Error).message;
		} finally {
			busy = false;
		}
	}

	const overridden = $derived(
		!!(info?.book.title_override || info?.book.authors_override || info?.book.cover_override)
	);
	function resetOverride() {
		if (!info) return;
		library.commit([
			{
				type: 'book.set',
				id: info.book.id,
				fields: { title_override: '', authors_override: [], cover_override: '' }
			}
		]);
	}

	async function suggest() {
		if (!info?.work) return;
		menu = false;
		try {
			await post(`/catalog/works/${info.work.id}/suggest`);
			toasts.show('Suggested for the shared catalog. An admin will review it.');
		} catch (e) {
			toasts.show((e as Error).message);
		}
	}

	// ---- Status ------------------------------------------------------------
	let pagesEditing = $state(false);
	// Where the progress slider is while it's being moved.
	let sliding = $state<number | null>(null);
	let setupOpen = $state(false);

	function play() {
		if (!info) return;
		if (info.state === 'finished') startReading(info, startLike(info));
		else if (r) resume(info);
		else setupOpen = true;
	}

	// ---- Rating & notes ---------------------------------------------------------
	let notes = $state('');
	let notesFor = '';
	let saved = $state(false);
	let notesTimer: ReturnType<typeof setTimeout>;
	$effect(() => {
		if (info && notesFor !== info.book.id) {
			notesFor = info.book.id;
			notes = info.book.notes;
		}
	});
	function onNotes() {
		saved = false;
		clearTimeout(notesTimer);
		notesTimer = setTimeout(() => {
			if (!info) return;
			library.commit([{ type: 'book.set', id: info.book.id, fields: { notes } }]);
			saved = true;
		}, 700);
	}
	function rate(n: number) {
		if (!info) return;
		library.commit([
			{ type: 'book.set', id: info.book.id, fields: { rating: info.book.rating === n ? 0 : n } }
		]);
	}

	// ---- Tags ---------------------------------------------------------------
	const allTags = $derived([...new Set(liveBooks(library.view).flatMap((b) => b.tags))]);
	function addTag(tag: string) {
		if (info) library.commit([{ type: 'tag.set', book_id: info.book.id, tag, present: true }]);
	}
	function removeTag(tag: string) {
		if (info) library.commit([{ type: 'tag.set', book_id: info.book.id, tag, present: false }]);
	}

	// ---- Libraries ----------------------------------------------------------
	/** The libraries holding the book (a book added on this device and not
	 *  synced yet: the default one, where it's going). */
	const inLibs = $derived.by(() => {
		if (!info) return [];
		const ids = info.book.library_ids;
		if (ids.length) return booksLibraries(library.view, ids);
		const d = defaultLibrary(library.view);
		return d ? [d] : [];
	});

	// ---- Copies -------------------------------------------------------------
	const copies = $derived(
		[...library.view.copies.values()].filter((c) => c.book_id === id && !c.deleted)
	);
	const editions = $derived(info?.work?.editions ?? []);
	let adding = $state(false);
	let newFormat = $state('Paperback');
	let newEdition = $state('');
	let newLocation = $state('');
	let newLibrary = $state('');
	function openAddCopy() {
		// The default library if it holds the book, else the first that does.
		newLibrary = (inLibs.find((l) => l.default) ?? inLibs[0])?.id ?? '';
		adding = true;
	}
	const libName = (lid: string) => library.view.libraries.get(lid)?.name ?? '';

	function editionLabel(e: EditionRow | undefined): string {
		if (!e) return 'Unknown edition';
		return (
			[e.publisher, e.binding, e.year].filter((x) => x != null && x !== '').join(', ') || 'Edition'
		);
	}
	function addCopy(e: SubmitEvent) {
		e.preventDefault();
		if (!info) return;
		library.commit([
			{
				type: 'copy.create',
				id: uuidv7(),
				book_id: info.book.id,
				...(newLibrary ? { library_id: newLibrary } : {}),
				format: newFormat,
				location: newLocation.trim(),
				edition_id: newEdition || null
			}
		]);
		adding = false;
		newLocation = '';
		newEdition = '';
	}
	function removeCopy(copyId: string) {
		library.commit([{ type: 'copy.delete', id: copyId }]);
		toasts.show('Copy removed');
	}

	// ---- Activity -----------------------------------------------------------
	// Pages and percent read per day (forward moves only); a reading tracked
	// by percent adds no pages.
	const activity = $derived.by(() => {
		const pages = new Map<string, number>();
		const percent = new Map<string, number>();
		for (const rd of info?.readings ?? [])
			for (const e of eventsOf(library.view, rd.id)) {
				if (e.to_page <= e.from_page) continue;
				const m = e.unit === 'percent' ? percent : pages;
				m.set(e.local_date, (m.get(e.local_date) ?? 0) + (e.to_page - e.from_page));
			}
		return { pages, percent };
	});
	const perDay = $derived(activity.pages);
	const todayPages = $derived(r ? pagesOn(library.view, r, day) : 0);
	const totalPages = $derived([...perDay.values()].reduce((a, b) => a + b, 0));
	const daysRead = $derived(new Set([...perDay.keys(), ...activity.percent.keys()]).size);

	type Line = { date: string; from: number; to: number; rewind: boolean; percent: boolean };
	function summaries(readingId: string): Line[] {
		const lines: Line[] = [];
		for (const e of eventsOf(library.view, readingId)) {
			const rewind = e.to_page < e.from_page;
			const percent = e.unit === 'percent';
			const prev = lines.at(-1);
			if (!rewind && prev && !prev.rewind && prev.percent === percent && prev.date === e.local_date)
				prev.to = e.to_page;
			else lines.push({ date: e.local_date, from: e.from_page, to: e.to_page, rewind, percent });
		}
		return lines.reverse();
	}
	const at = (l: Line, n: number) => (l.percent ? `${n}%` : `page ${n}`);

	// A finished reading without its date gets one inline; readings can be
	// deleted (after asking: there's no undo).
	let finishDates = $state<Record<string, string>>({});
	function saveFinishDate(e: SubmitEvent, readingId: string) {
		e.preventDefault();
		const date = finishDates[readingId];
		if (info && date) dateReading(info, readingId, date);
	}
	let deleting = $state<{ id: string; n: number; days: number } | null>(null);
	function confirmDelete() {
		if (info && deleting) deleteReading(info, deleting.id);
		deleting = null;
	}
</script>

<svelte:window onclick={() => (menu = false)} />

{#if !library.ready}
	<p class="pad muted">Loading…</p>
{:else if !info}
	<div class="pad">
		<p>This book isn't in your catalog.</p>
		<a class="link" href={origin.section.href}>Back to {origin.section.label}</a>
	</div>
{:else}
	<div class="topbar">
		<Breadcrumbs
			items={[
				{ label: origin.section.label, href: origin.section.href, onclick: back },
				{ label: info.title }
			]}
		/>
		<div class="menu-wrap">
			<button
				class="more"
				type="button"
				aria-label="More actions"
				aria-haspopup="true"
				aria-expanded={menu}
				onclick={(e) => {
					e.stopPropagation();
					menu = !menu;
				}}>⋯</button
			>
			{#if menu}
				<div class="menu" role="menu">
					<button type="button" role="menuitem" onclick={openEdit}>Edit details</button>
					{#if info.work?.private && !info.work.suggested}
						<button type="button" role="menuitem" onclick={suggest}
							>Suggest for shared catalog</button
						>
					{/if}
				</div>
			{/if}
		</div>
	</div>

	<header class="head">
		<div class="art">
			<Cover title={info.title} author={info.authors[0] ?? ''} cover={info.cover} size="m" />
		</div>
		<div>
			<h1>{info.title}</h1>
			<div class="by">{info.authors.join(', ')}</div>
			{#each others as p (p.name + p.role)}<div class="pub">
					{roleLabel[p.role] ?? p.role}
					{p.name}
				</div>{/each}
			{#if info.work?.first_year}<div class="pub">First published {info.work.first_year}</div>{/if}
			{#if info.work?.private}<div class="pub">
					{info.work.suggested
						? 'Suggested for the shared catalog'
						: inLibs.some((l) => l.owners.length > 1)
							? 'Only the owners of its libraries can see this entry'
							: 'Only you can see this entry'}
				</div>{/if}
			{#if overridden}
				<div class="pub">
					You've edited these details. <button class="link" type="button" onclick={resetOverride}
						>Reset to catalog</button
					>
				</div>
			{/if}
			<div class="libline">
				<LibraryPicker
					ids={[info.book.id]}
					label="File in…"
					onleft={() => goto('/catalog', { replaceState: true })}
				/>
			</div>
		</div>
	</header>

	{#if editing}
		<section class="block">
			<h2>Edit details (only for you)</h2>
			<form class="form" onsubmit={saveEdit}>
				<label class="field">Title<input bind:value={editTitle} /></label>
				<label class="field">Authors, separated by commas<input bind:value={editAuthors} /></label>
				<label class="field"
					>Cover image<input type="file" accept="image/*" bind:files={coverFile} /></label
				>
				{#if editError}<p class="error" role="alert">{editError}</p>{/if}
				<div class="row-end">
					<button class="btn" type="button" onclick={() => (editing = false)}>Cancel</button>
					<button class="btn primary" type="submit" disabled={busy}>Save</button>
				</div>
			</form>
		</section>
	{/if}

	<section class="block">
		<div class="status">
			<div>
				<span class="pill {info.state}"
					>{info.state === 'active'
						? 'Currently Reading'
						: info.state === 'finished'
							? 'Read'
							: 'Shelved'}</span
				>
				{#if r && info.state === 'finished'}<div class="bar"><span></span></div>
				{:else if r}<ProgressSlider
						{info}
						bind:preview={sliding}
						muted={info.state !== 'active'}
					/>{/if}
				<div class="meta">
					{#if pagesEditing && r}
						<ProgressEditor {info} ondone={() => (pagesEditing = false)} />
					{:else if info.state === 'finished'}
						<!-- The pill already says Read: only the date, when known. -->
						{#if r?.finished_on && r.finished_on !== UNKNOWN_DATE}<span
								>{fmtDate(r.finished_on)}</span
							>{/if}
					{:else if r}
						<button
							class="pos"
							class:moving={sliding !== null}
							type="button"
							onclick={() => (pagesEditing = true)}
							>{progressText(sliding === null ? r : { ...r, pos: sliding })}</button
						>
						{#if todayPages > 0}<span class="today"
								>+{r.unit === 'percent' ? `${todayPages}%` : plural(todayPages, 'page', 'pages')} today</span
							>{/if}
					{:else}
						<span>Not started</span>
					{/if}
				</div>
			</div>
			{#if !pagesEditing && !setupOpen}
				<div class="actions">
					{#if info.state === 'finished'}
						<button class="play" type="button" onclick={play}
							><Icon name="play" size={14} /> Re-read</button
						>
					{:else}
						<ReadingButtons {info} onsetup={() => (setupOpen = true)} />
					{/if}
				</div>
			{/if}
		</div>
		{#if setupOpen}
			<div class="form">
				<StartForm
					{info}
					oncancel={() => (setupOpen = false)}
					onstart={(start) => {
						setupOpen = false;
						if (info) startReading(info, start);
					}}
				/>
			</div>
		{/if}
	</section>

	<section class="block">
		<h2>Rating and notes <span class="saved">{saved ? 'Saved' : ''}</span></h2>
		<div class="stars" role="radiogroup" aria-label="Rating">
			{#each [1, 2, 3, 4, 5] as n (n)}
				<button
					type="button"
					role="radio"
					aria-checked={info.book.rating === n}
					aria-label="{n} {n === 1 ? 'star' : 'stars'}"
					class:on={n <= info.book.rating}
					onclick={() => rate(n)}
					><Icon name="star" size={28} filled={n <= info.book.rating} /></button
				>
			{/each}
		</div>
		<textarea
			bind:value={notes}
			oninput={onNotes}
			placeholder="Private notes about this book"
			aria-label="Notes"></textarea>
	</section>

	<section class="block">
		<h2>Tags</h2>
		<div class="tags">
			{#each info.tags as t (t)}
				<span class="tag"
					>{t}<button type="button" aria-label="Remove tag {t}" onclick={() => removeTag(t)}
						>×</button
					></span
				>
			{/each}
			<TagInput existing={allTags} current={info.tags} onadd={addTag} />
		</div>
	</section>

	<section class="block">
		<h2>
			<span>Copies{copies.length ? ' · owned' : ''}</span>
			{#if !adding}<button class="link" type="button" onclick={openAddCopy}>+ Add copy</button>{/if}
		</h2>
		{#if copies.length}
			<ul class="copies">
				{#each copies as c (c.id)}
					<li>
						<div>
							<b>{c.format}</b> · <span class="muted">{c.location || 'No location'}</span>
							{#if libName(c.library_id)}<span class="muted"> · {libName(c.library_id)}</span>{/if}
							<div class="ed">{editionLabel(editions.find((e) => e.id === c.edition_id))}</div>
						</div>
						<button
							class="x"
							type="button"
							aria-label="Remove this copy"
							onclick={() => removeCopy(c.id)}>×</button
						>
					</li>
				{/each}
			</ul>
		{:else if !adding}
			<p class="help">You don't own a copy. Add one to mark this book as owned.</p>
		{/if}
		{#if adding}
			<form class="form" onsubmit={addCopy}>
				<div class="two">
					<label class="field"
						>Format<select bind:value={newFormat}
							>{#each FORMATS as f (f)}<option>{f}</option>{/each}</select
						></label
					>
					<label class="field"
						>Edition<select bind:value={newEdition}
							>{#each editions as e (e.id)}<option value={e.id}>{editionLabel(e)}</option
								>{/each}<option value="">Unknown edition</option></select
						></label
					>
				</div>
				<div class="two">
					<label class="field"
						>Location<input bind:value={newLocation} placeholder="e.g. Office, top shelf" /></label
					>
					<label class="field"
						>Library<select bind:value={newLibrary}
							>{#each inLibs as l (l.id)}<option value={l.id}>{l.name}</option>{/each}</select
						></label
					>
				</div>
				<div class="row-end">
					<button class="btn" type="button" onclick={() => (adding = false)}>Cancel</button>
					<button class="btn primary" type="submit">Add copy</button>
				</div>
			</form>
		{/if}
	</section>

	<section class="block">
		<h2>Reading activity</h2>
		{#if info.readings.length}
			<div class="stats">
				<!-- Only what was logged: an imported finished read may have neither. -->
				{#if daysRead}<span><b>{daysRead}</b> {daysRead === 1 ? 'day' : 'days'} read</span>{/if}
				{#if totalPages}<span><b>{totalPages}</b> {totalPages === 1 ? 'page' : 'pages'}</span>{/if}
				<span
					><b>{info.readings.length}</b> {info.readings.length === 1 ? 'reading' : 'readings'}</span
				>
			</div>
			<ActivityCalendar
				{perDay}
				percentPerDay={activity.percent}
				today={day}
				includeYear={r && !r.finished_on ? Number(day.slice(0, 4)) : null}
			/>
			{#each [...info.readings].reverse() as rd, i (rd.id)}
				{@const lines = summaries(rd.id)}
				<details class="reading" open={i === 0}>
					<summary
						><span class="rt">Reading {info.readings.length - i}</span><span class="muted"
							>{readingSpan(rd.started_on, rd.finished_on)}</span
						></summary
					>
					{#if lines.length}
						<!-- Scrolls when long, so keyboard users need to reach it (WCAG 2.1.1). -->
						<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
						<div
							class="days-scroll"
							role="region"
							tabindex="0"
							aria-label="Days read in reading {info.readings.length - i}"
						>
							<ul class="days">
								{#each lines as l, j (j)}
									<li>
										<span class="muted">{fmtMonthDay(l.date)}</span>
										{#if l.rewind}<span class="rewind"
												>moved back {at(l, l.from)} → {l.percent ? `${l.to}%` : l.to}</span
											><span></span>
										{:else}<span>{at(l, l.from)} → {l.percent ? `${l.to}%` : l.to}</span><span
												class="delta">+{l.to - l.from}{l.percent ? '%' : ''}</span
											>{/if}
									</li>
								{/each}
							</ul>
						</div>
					{:else}
						<p class="empty">{rd.finished_on ? 'No pages logged' : 'No progress yet'}</p>
					{/if}
					<div class="reading-foot">
						{#if rd.finished_on === UNKNOWN_DATE}
							<form class="when" onsubmit={(e) => saveFinishDate(e, rd.id)}>
								<label
									>Finished on <input
										type="date"
										min={rd.started_on === UNKNOWN_DATE ? undefined : rd.started_on}
										max={day}
										required
										bind:value={finishDates[rd.id]}
									/></label
								>
								<button class="btn sm" type="submit" disabled={!finishDates[rd.id]}
									>Save date</button
								>
							</form>
						{/if}
						<button
							class="link danger"
							type="button"
							onclick={() =>
								(deleting = {
									id: rd.id,
									n: info.readings.length - i,
									days: new Set(eventsOf(library.view, rd.id).map((e) => e.local_date)).size
								})}>Delete reading</button
						>
					</div>
				</details>
			{/each}
		{:else}
			<p class="help">No reading yet.</p>
		{/if}
	</section>

	{#if deleting}
		<div class="dialog-back" role="presentation">
			<div
				class="dialog"
				role="dialog"
				aria-modal="true"
				aria-labelledby="rd-h"
				use:modal={() => (deleting = null)}
			>
				<h3 id="rd-h">Delete reading {deleting.n}?</h3>
				<p>
					This permanently deletes the reading{deleting.days
						? ` with ${plural(deleting.days, 'day', 'days')} of activity`
						: ''}.
					{info.readings.length === 1 ? 'With no reading left, the book is Shelved again.' : ''} This
					can't be undone.
				</p>
				<div class="row-end">
					<button class="btn" type="button" onclick={() => (deleting = null)}>Cancel</button>
					<button class="btn danger" type="button" onclick={confirmDelete}>Delete</button>
				</div>
			</div>
		</div>
	{/if}
{/if}

<style>
	.pad {
		padding: 24px 16px;
	}
	.muted {
		color: var(--muted);
	}
	.topbar {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		padding: 16px 12px 4px 20px;
	}
	.libline {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 4px 8px;
		margin-top: 10px;
		font-size: 14px;
	}
	.menu-wrap {
		position: relative;
	}
	.more {
		background: none;
		border: 0;
		font-size: 20px;
		padding: 2px 10px;
		border-radius: 8px;
		cursor: pointer;
		color: var(--accent);
	}
	.menu {
		position: absolute;
		right: 0;
		top: 36px;
		z-index: 10;
		background: var(--surface);
		border: 1px solid var(--line);
		border-radius: 12px;
		box-shadow: 0 8px 28px rgb(0 0 0 / 0.16);
		display: grid;
		min-width: 230px;
		padding: 4px;
	}
	.menu button {
		text-align: left;
		background: none;
		border: 0;
		padding: 9px 12px;
		border-radius: 8px;
		cursor: pointer;
	}
	@media (hover: hover) {
		.menu button:hover {
			background: var(--bg);
		}
	}
	.menu button:active {
		background: var(--bg);
		opacity: 1;
	}
	.head {
		display: grid;
		grid-template-columns: 108px minmax(0, 1fr);
		gap: 16px;
		padding: 4px 18px 18px;
		align-items: end;
	}
	.art {
		aspect-ratio: 2 / 3;
	}
	h1 {
		margin: 0;
		font-size: 24px;
		font-weight: 600;
		line-height: 1.2;
		text-wrap: balance;
	}
	.by {
		color: var(--muted);
		margin-top: 2px;
	}
	.pub {
		color: var(--muted);
		font-size: 14px;
		margin-top: 4px;
	}
	.block {
		padding: 14px 18px;
		border-top: 1px solid var(--line);
		display: grid;
		gap: 10px;
	}
	h2 {
		margin: 0;
		font-size: 13px;
		font-weight: 600;
		text-transform: uppercase;
		letter-spacing: 0.06em;
		color: var(--muted);
		display: flex;
		justify-content: space-between;
		align-items: center;
	}
	h2 .link {
		text-transform: none;
		letter-spacing: 0;
		font-size: 14px;
	}
	.saved {
		text-transform: none;
		letter-spacing: 0;
		font-weight: 400;
	}
	.form {
		display: grid;
		gap: 10px;
		padding: 12px;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--bg);
	}
	.two {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 10px;
	}
	.status {
		display: grid;
		grid-template-columns: minmax(0, 1fr) auto;
		gap: 12px;
		align-items: center;
	}
	.pill {
		display: inline-block;
		font-size: 13px;
		font-weight: 600;
		padding: 1px 9px;
		border-radius: 999px;
		background: var(--bg);
		color: var(--muted);
	}
	.pill.active,
	.pill.finished {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.bar {
		height: 4px;
		border-radius: 2px;
		background: var(--line);
		margin: 10px 0 8px;
		overflow: hidden;
	}
	/* Finished: a full bar, nothing to move. */
	.bar span {
		display: block;
		height: 100%;
		background: var(--accent);
	}
	.pos.moving {
		color: var(--accent);
	}
	.meta {
		display: flex;
		flex-wrap: wrap;
		gap: 4px 10px;
		align-items: center;
		font-size: 14px;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.pos {
		background: none;
		border: 0;
		padding: 2px 6px;
		margin-left: -6px;
		border-radius: 6px;
		color: var(--ink);
		font-weight: 500;
		cursor: text;
		text-decoration: underline dashed color-mix(in srgb, currentColor 35%, transparent);
		text-decoration-thickness: 1px;
		text-underline-offset: 4px;
	}
	.today {
		color: var(--accent);
		font-weight: 500;
	}
	.actions {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	.play {
		display: inline-flex;
		align-items: center;
		cursor: pointer;
		gap: 7px;
		height: 40px;
		padding: 0 16px 0 14px;
		border-radius: 999px;
		border: 1px solid var(--line);
		background: var(--surface);
		color: var(--accent);
		font-weight: 550;
	}
	@media (hover: hover) {
		.play:hover {
			border-color: var(--accent);
		}
	}
	.play:active {
		transform: scale(0.94);
	}
	.stars {
		display: flex;
		gap: 2px;
	}
	.stars button {
		background: none;
		border: 0;
		padding: 2px;
		/* 3:1 against the page in both modes (WCAG non-text contrast). */
		color: color-mix(in srgb, var(--muted) 70%, var(--surface));
		cursor: pointer;
	}
	.stars button.on {
		color: var(--accent);
	}
	textarea {
		width: 100%;
		min-height: 80px;
		resize: vertical;
		padding: 9px 11px;
		border: 1px solid var(--line);
		border-radius: 10px;
		background: var(--surface);
		line-height: 1.45;
	}
	.tags {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
	}
	.tag {
		display: inline-flex;
		align-items: center;
		gap: 2px;
		padding: 2px 4px 2px 10px;
		border-radius: 999px;
		background: var(--accent-soft);
		color: var(--accent);
		font-size: 14px;
	}
	.tag::before {
		content: '#';
		opacity: 0.6;
	}
	.tag button {
		background: none;
		border: 0;
		color: inherit;
		cursor: pointer;
		padding: 0 5px;
	}
	.copies {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 6px;
	}
	.copies li {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 8px;
		padding: 8px 10px;
		border: 1px solid var(--line);
		border-radius: 10px;
	}
	.copies b {
		font-weight: 600;
	}
	.ed {
		font-size: 13px;
		color: var(--muted);
	}
	.x {
		background: none;
		border: 0;
		color: var(--muted);
		cursor: pointer;
		padding: 2px 8px;
		font-size: 18px;
	}
	.stats {
		display: flex;
		gap: 14px;
		font-size: 14px;
		color: var(--muted);
		font-variant-numeric: tabular-nums;
	}
	.stats b {
		color: var(--ink);
	}
	details.reading {
		border: 1px solid var(--line);
		border-radius: 10px;
	}
	summary {
		cursor: pointer;
		padding: 8px 12px;
		display: flex;
		justify-content: space-between;
		gap: 8px;
		font-size: 15px;
	}
	.rt {
		font-weight: 600;
	}
	.days {
		list-style: none;
		margin: 0;
		padding: 0 12px 10px;
		display: grid;
		gap: 2px;
		font-size: 14px;
		font-variant-numeric: tabular-nums;
	}
	.days-scroll {
		max-height: 260px;
		overflow-y: auto;
	}
	.empty {
		margin: 0;
		padding: 0 12px 10px;
		font-size: 14px;
		color: var(--muted);
		font-style: italic;
	}
	.reading-foot {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: center;
		gap: 8px 12px;
		padding: 2px 12px 10px;
		border-top: 1px solid var(--line);
		padding-top: 8px;
		font-size: 14px;
	}
	.reading-foot .danger {
		margin-left: auto;
		color: var(--danger);
	}
	.when {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
	}
	.when label {
		display: flex;
		align-items: center;
		gap: 8px;
		color: var(--muted);
	}
	.when input {
		padding: 5px 8px;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--surface);
		color: var(--ink);
	}
	.days li {
		display: grid;
		grid-template-columns: 64px minmax(0, 1fr) auto;
		gap: 8px;
	}
	.delta {
		color: var(--accent);
		font-weight: 500;
	}
	.rewind {
		color: var(--muted);
		font-style: italic;
	}
	.dialog-back {
		position: fixed;
		inset: 0;
		background: rgb(0 0 0 / 0.4);
		display: grid;
		place-items: center;
		padding: 20px;
		z-index: 50;
	}
	.dialog {
		background: var(--surface);
		border-radius: 14px;
		padding: 18px;
		display: grid;
		gap: 12px;
		max-width: 360px;
	}
	.dialog h3 {
		margin: 0;
		font-size: 18px;
	}
	.dialog p {
		margin: 0;
		color: var(--muted);
	}
</style>
