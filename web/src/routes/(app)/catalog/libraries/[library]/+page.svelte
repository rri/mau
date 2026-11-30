<script lang="ts">
	// Catalog › Libraries › a library: its name, whether it's the default,
	// its owners, and leaving it. Nobody deletes a library: one nobody owns
	// goes by itself.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { get, patch, post } from '#lib/api/client.ts';
	import type { LibraryInvite } from '#lib/api/generated/LibraryInvite.ts';
	import type { LeaveBooks } from '#lib/api/generated/LeaveBooks.ts';
	import type { LeaveResult } from '#lib/api/generated/LeaveResult.ts';
	import { library } from '#lib/library.svelte.ts';
	import { DEFAULT_WARNING, SHARE_DEFAULT_WARNING, librariesOf } from '#lib/libraries.ts';
	import AskDialog from '#lib/components/AskDialog.svelte';
	import { plural } from '#lib/derive.ts';
	import { dateOfMs, fmtDate } from '#lib/dates.ts';
	import { auth } from '#lib/auth.svelte.ts';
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

	// ---- Invites ------------------------------------------------------------
	let invites = $state<LibraryInvite[]>([]);
	let note = $state('');
	let inviteError = $state('');

	async function loadInvites() {
		try {
			invites = await get<LibraryInvite[]>(`/libraries/${id}/invites`);
		} catch {
			// Offline: shown again once back.
		}
	}
	$effect(() => {
		if (id && lib && library.online) loadInvites();
	});

	const linkOf = (i: LibraryInvite) => `${location.origin}/join/${i.token}`;
	const day = 24 * 60 * 60 * 1000;
	const when = (ms: number) => fmtDate(dateOfMs(ms, auth.me?.time_zone ?? 'UTC'));
	function expiresIn(ms: number) {
		const left = ms - Date.now();
		if (left >= day) return `Expires in ${plural(Math.floor(left / day), 'day', 'days')}`;
		const hours = Math.max(1, Math.floor(left / (60 * 60 * 1000)));
		return `Expires in ${plural(hours, 'hour', 'hours')}`;
	}
	function ended(i: LibraryInvite) {
		const by = i.answered_by ?? 'someone';
		const at = i.answered_at ? ` · ${when(i.answered_at)}` : '';
		switch (i.state) {
			case 'accepted':
				return `Accepted by ${by}${at}`;
			case 'declined':
				return `Declined by ${by}${at}`;
			case 'revoked':
				return `Revoked${at}`;
			default:
				return `Expired · ${when(i.expires_at)}`;
		}
	}

	/** Asking first: making it the default, or sharing the default. */
	let asking = $state<'default' | 'share' | null>(null);

	function invite(e: SubmitEvent) {
		e.preventDefault();
		if (lib?.default) asking = 'share';
		else createInvite();
	}
	async function createInvite() {
		asking = null;
		inviteError = '';
		busy = true;
		try {
			const made = await post<LibraryInvite>(`/libraries/${id}/invites`, { note });
			note = '';
			await loadInvites();
			await copyLink(made);
		} catch (err) {
			inviteError = (err as Error).message;
		} finally {
			busy = false;
		}
	}
	async function copyLink(i: LibraryInvite) {
		try {
			await navigator.clipboard.writeText(linkOf(i));
			toasts.show(`Copied the invite link for ${i.note}`);
		} catch {
			toasts.show(linkOf(i));
		}
	}
	async function revoke(i: LibraryInvite) {
		inviteError = '';
		try {
			await post(`/libraries/${id}/invites/${i.id}/revoke`);
			toasts.show(`Revoked the invite for ${i.note}`);
			await loadInvites();
		} catch (err) {
			inviteError = (err as Error).message;
		}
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
					onclick={() => (asking = 'default')}>Make default</button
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
		<h2>Invites</h2>
		<p class="help">Each link lets one person join as an owner, within 7 days.</p>
		<form class="inv-form" onsubmit={invite}>
			<label class="field"
				>Who is it for?<input
					bind:value={note}
					maxlength="80"
					placeholder="A name or a note"
					disabled={!library.online}
				/></label
			>
			<button class="btn" type="submit" disabled={busy || !library.online || !note.trim()}
				>Create invite link</button
			>
		</form>
		{#if inviteError}<p class="error" role="alert">{inviteError}</p>{/if}
		{#if invites.length}
			<div class="cards">
				{#each invites as i (i.id)}
					<div class="card" class:done={i.state !== 'pending'}>
						<div class="top">
							<span class="name">{i.note}</span>
							{#if i.state === 'pending'}<span class="pill acc">Pending</span>{/if}
						</div>
						{#if i.state === 'pending'}
							<div class="meta">
								{expiresIn(i.expires_at)}{i.created_by ? ` · by ${i.created_by}` : ''}
							</div>
							<div class="meta mono link-text">{linkOf(i)}</div>
							<div class="acts">
								<button class="btn sm" type="button" onclick={() => copyLink(i)}>Copy link</button>
								<button class="btn sm danger-ghost" type="button" onclick={() => revoke(i)}
									>Revoke</button
								>
							</div>
						{:else}
							<div class="meta">{ended(i)}</div>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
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

	{#if asking === 'default'}
		<AskDialog
			title="Make {lib.name} your default library?"
			text={DEFAULT_WARNING}
			action="Make default"
			onconfirm={() => {
				asking = null;
				save({ default: true }, `${lib.name} is your default library`);
			}}
			oncancel={() => (asking = null)}
		/>
	{:else if asking === 'share'}
		<AskDialog
			title="Share your default library?"
			text={SHARE_DEFAULT_WARNING}
			action="Create invite link"
			onconfirm={createInvite}
			oncancel={() => (asking = null)}
		/>
	{/if}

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
	.inv-form {
		display: flex;
		align-items: flex-end;
		gap: 8px;
		flex-wrap: wrap;
	}
	.inv-form .field {
		flex: 1 1 220px;
	}
	.cards {
		margin-top: 12px;
	}
	.card.done .name {
		color: var(--muted);
	}
	.link-text {
		overflow-wrap: anywhere;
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
