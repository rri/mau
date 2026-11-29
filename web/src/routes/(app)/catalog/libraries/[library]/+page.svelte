<script lang="ts">
	// Catalog › Libraries › a library: its name, whether it's the default,
	// its owners, and leaving it. Nobody deletes a library: one nobody owns
	// goes by itself.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { patch, post } from '#lib/api/client.ts';
	import type { LeaveBooks } from '#lib/api/generated/LeaveBooks.ts';
	import type { LeaveResult } from '#lib/api/generated/LeaveResult.ts';
	import { library } from '#lib/library.svelte.ts';
	import { librariesOf } from '#lib/libraries.ts';
	import { plural } from '#lib/derive.ts';
	import { modal } from '#lib/modal.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import Breadcrumbs from '#lib/components/Breadcrumbs.svelte';
	import LibraryName from '#lib/components/LibraryName.svelte';

	const id = $derived(page.params.library ?? '');
	const lib = $derived(library.view.libraries.get(id));
	const others = $derived(librariesOf(library.view).filter((l) => l.id !== id));

	/** The library's books, and which carry the reader's data (started,
	 *  finished, active, rated, with notes) or are also in another library. */
	const held = $derived.by(() => {
		const v = library.view;
		const started = new Set<string>();
		for (const r of v.readings.values()) if (!r.deleted) started.add(r.book_id);
		return [...v.books.values()]
			.filter((b) => !b.deleted && b.library_ids.includes(id))
			.map((b) => ({
				mine: b.active || b.rating > 0 || b.notes !== '' || started.has(b.id),
				elsewhere: b.library_ids.some((l) => l !== id)
			}));
	});

	let name = $state('');
	$effect(() => {
		if (lib) name = lib.name;
	});
	let error = $state('');
	let busy = $state(false);

	async function save(body: object, message: string) {
		error = '';
		busy = true;
		try {
			await patch(`/libraries/${id}`, body);
			await library.sync();
			toasts.show(message);
		} catch (err) {
			error = (err as Error).message;
		} finally {
			busy = false;
		}
	}

	function rename(e: SubmitEvent) {
		e.preventDefault();
		save({ name }, 'Renamed');
	}

	// ---- Leaving ------------------------------------------------------------
	let leaving = $state(false);
	let copy = $state(true);
	let into = $state('');
	let leaveError = $state('');
	/** Books in no other library of the reader's: lost without copying. */
	const lost = $derived(held.filter((b) => !b.elsewhere).length);

	function openLeave() {
		into = (others.find((l) => l.default) ?? others[0])?.id ?? '';
		// Nothing in it, nothing to copy.
		copy = held.length > 0;
		leaveError = '';
		leaving = true;
	}

	async function leave() {
		leaveError = '';
		busy = true;
		const name = lib?.name ?? 'the library';
		// Copying: the books go into the other library. Owned copies stay with
		// the library while others own it; with nobody left, they come too.
		const books: LeaveBooks = !copy
			? 'none'
			: (lib?.owners.length ?? 1) > 1
				? 'all'
				: 'with_copies';
		try {
			const r = await post<LeaveResult>(
				`/libraries/${id}/leave`,
				copy ? { into, books } : { books }
			);
			await library.sync();
			leaving = false;
			const to = library.view.libraries.get(into)?.name ?? 'your library';
			const moved = Number(r.moved);
			const removed = Number(r.removed);
			toasts.show(
				`Left ${name}` +
					(moved ? `: ${plural(moved, 'book', 'books')} copied to ${to}` : '') +
					(removed ? `${moved ? ',' : ':'} ${removed} gone from your catalog` : '')
			);
			goto('/catalog/libraries');
		} catch (err) {
			leaveError = (err as Error).message;
		} finally {
			busy = false;
		}
	}
</script>

<header class="page-head">
	<Breadcrumbs
		items={[
			{ label: 'Catalog', href: '/catalog' },
			{ label: 'Libraries', href: '/catalog/libraries' },
			{ label: lib?.name ?? 'Library' }
		]}
	/>
	<h1>
		{#if lib}<LibraryName library={lib} />{:else}Library{/if}
	</h1>
</header>

{#if !library.ready}
	<p class="help pad">Loading your library…</p>
{:else if !lib}
	<div class="sec">
		<p>This isn't one of your libraries.</p>
		<p><a class="link" href="/catalog/libraries">Back to Libraries</a></p>
	</div>
{:else}
	<div class="sec">
		<p class="status">
			{plural(held.length, 'book', 'books')}
			{#if lib.default}<span class="pill acc">Default</span>{/if}
		</p>
		{#if lib.default}
			<p class="help">New books are added to this library by default.</p>
		{:else}
			<div class="row-end">
				<button
					class="btn"
					type="button"
					disabled={busy || !library.online}
					onclick={() => save({ default: true }, `${lib.name} is your default library`)}
					>Make default</button
				>
			</div>
		{/if}
	</div>

	<form class="sec" onsubmit={rename}>
		<h2>Name</h2>
		<label class="field"
			>Library name<input bind:value={name} maxlength="60" disabled={!library.online} /></label
		>
		{#if lib.owners.length > 1}
			<p class="help">Renaming it renames it for everyone who owns it.</p>
		{/if}
		<div class="row-end">
			<button
				class="btn"
				type="submit"
				disabled={busy || !library.online || !name.trim() || name.trim() === lib.name}
				>Rename</button
			>
		</div>
	</form>

	<div class="sec">
		<h2>Owners</h2>
		<ul class="owners">
			{#each lib.owners as o (o.username)}
				<li>{o.display_name} <span class="muted">@{o.username}{o.me ? ' (you)' : ''}</span></li>
			{/each}
		</ul>
	</div>

	<div class="sec">
		<h2>Leave library</h2>
		{#if lib.default}
			<p class="help">
				You cannot leave your default library. {others.length
					? 'Make another library your default first.'
					: 'Create another library and make it your default first.'}
			</p>
		{:else if lib.owners.length === 1}
			<p class="help">
				You are the sole owner of this library, so it will be deleted when you leave. This action
				cannot be undone.
			</p>
		{/if}
		<div class="row-end">
			<button
				class="btn danger-ghost"
				type="button"
				disabled={lib.default || busy || !library.online}
				onclick={openLeave}>Leave library…</button
			>
		</div>
	</div>
	{#if !library.online}<p class="help pad">Changing libraries needs a connection.</p>{/if}
	{#if error}<p class="error pad" role="alert">{error}</p>{/if}

	{#if leaving}
		<div class="dialog-back" role="presentation">
			<div
				class="dialog"
				role="dialog"
				aria-modal="true"
				aria-labelledby="leave-h"
				use:modal={() => (leaving = false)}
			>
				<h3 id="leave-h">Leave {lib.name}?</h3>
				{#if held.length}<p>
						To avoid losing data, you may copy all your books to another library before you leave.
						Would you like to do that?
					</p>
					<div class="radio-list" role="radiogroup" aria-label="Your books">
						<label class="radio"
							><input type="radio" name="copy" value={true} bind:group={copy} />
							<span>Copy all my books</span></label
						>
						<select
							class="into"
							aria-label="Library to copy them to"
							bind:value={into}
							disabled={!copy}
						>
							{#each others as l (l.id)}<option value={l.id}
									>{l.name}{l.default ? ' (default)' : ''}</option
								>{/each}
						</select>
						<label class="radio"
							><input type="radio" name="copy" value={false} bind:group={copy} />
							<span
								>Don't copy any books <small
									>{lost
										? `${plural(lost, 'book', 'books')} will be lost from your catalog`
										: 'No book will be lost from your catalog'}</small
								></span
							></label
						>
					</div>{/if}
				{#if leaveError}<p class="error" role="alert">{leaveError}</p>{/if}
				<div class="row-end">
					<button class="btn" type="button" onclick={() => (leaving = false)}>Cancel</button>
					<button
						class="btn danger"
						type="button"
						disabled={busy || (copy && !into)}
						onclick={leave}>Leave library</button
					>
				</div>
			</div>
		</div>
	{/if}
{/if}

<style>
	.pad {
		padding: 0 20px;
	}
	.status {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
	}
	.owners {
		margin: 0;
		padding-left: 1.2em;
	}
	.muted {
		color: var(--muted);
	}
	.dialog .radio-list {
		margin: 4px 0;
	}
	.into {
		margin: -2px 0 4px 34px;
		width: calc(100% - 34px);
		height: 38px;
		padding: 0 10px;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--surface);
		color: inherit;
		font: inherit;
	}
</style>
