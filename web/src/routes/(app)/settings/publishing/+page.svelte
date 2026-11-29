<script lang="ts">
	import { onMount } from 'svelte';
	import { del, get, patch, post } from '#lib/api/client.ts';
	import type { NewPublication } from '#lib/api/generated/NewPublication.ts';
	import type { Publication } from '#lib/api/generated/Publication.ts';
	import type { PublicationUpdate } from '#lib/api/generated/PublicationUpdate.ts';
	import { auth } from '#lib/auth.svelte.ts';
	import { liveBooks } from '#lib/derive.ts';
	import { library } from '#lib/library.svelte.ts';
	import { librariesOf } from '#lib/libraries.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import PageHead from '#lib/components/PageHead.svelte';

	let published = $state<Publication[]>([]);
	let loaded = $state(false);
	let error = $state('');
	let creating = $state(false);
	let kind = $state('finished');
	let tag = $state('');
	let libraryId = $state('');
	let ratings = $state(false);
	let notes = $state(false);

	const tags = $derived(
		[...new Set(liveBooks(library.view).flatMap((b) => b.tags))].sort((a, b) => a.localeCompare(b))
	);
	const libraries = $derived(librariesOf(library.view));
	// What's already published can't be again: greyed out.
	const isOut = (k: string, t?: string | null, l?: string | null) =>
		published.some(
			(p) => p.kind === k && (k !== 'tag' || p.tag === t) && (k !== 'library' || p.library_id === l)
		);
	const freeTags = $derived(tags.filter((t) => !isOut('tag', t)));
	const freeLibraries = $derived(libraries.filter((l) => !isOut('library', null, l.id)));
	/** What can be published, in the menu's order, and why not when not. */
	const kinds = $derived([
		{ value: 'active', name: 'Currently Reading', off: isOut('active') ? 'published' : '' },
		{ value: 'shelved', name: 'Shelved', off: isOut('shelved') ? 'published' : '' },
		{ value: 'finished', name: 'Read', off: isOut('finished') ? 'published' : '' },
		{ value: 'catalog', name: 'Entire catalog', off: isOut('catalog') ? 'published' : '' },
		{
			value: 'library',
			name: 'A library…',
			off: freeLibraries.length ? '' : 'all published'
		},
		{
			value: 'tag',
			name: 'A tag…',
			off: !tags.length ? 'no tags yet' : freeTags.length ? '' : 'all published'
		}
	]);
	const available = $derived(kinds.filter((k) => !k.off));
	// A tag or library starts on the first free one, so what's shown is what's sent.
	$effect(() => {
		if (kind === 'tag' && !freeTags.includes(tag)) tag = freeTags[0] ?? '';
		if (kind === 'library' && !freeLibraries.some((l) => l.id === libraryId))
			libraryId = freeLibraries[0]?.id ?? '';
	});
	const profileUrl = `${location.origin}/u/${auth.me?.username}`;
	const label = (p: Publication) =>
		p.kind === 'tag'
			? `#${p.tag}`
			: p.kind === 'library'
				? (library.view.libraries.get(p.library_id ?? '')?.name ?? 'A library')
				: (kinds.find((k) => k.value === p.kind)?.name ?? p.kind);

	const includes = (p: Publication) =>
		p.include_ratings && p.include_notes
			? 'Includes ratings and notes'
			: p.include_ratings
				? 'Includes ratings'
				: p.include_notes
					? 'Includes notes'
					: 'No ratings or notes';

	async function load() {
		try {
			published = await get<Publication[]>('/publications');
		} catch (e) {
			error = (e as Error).message;
		} finally {
			loaded = true;
		}
	}
	onMount(load);

	/** Each new item starts from the defaults: private extras off. */
	function startCreating() {
		kind = available[0]?.value ?? 'active';
		ratings = false;
		notes = false;
		error = '';
		creating = true;
	}

	async function create(e: SubmitEvent) {
		e.preventDefault();
		error = '';
		try {
			await post('/publications', {
				kind,
				tag: kind === 'tag' ? tag : null,
				library_id: kind === 'library' ? libraryId : undefined,
				include_ratings: ratings,
				include_notes: notes
			} satisfies NewPublication);
			creating = false;
			toasts.show('Published');
			load();
		} catch (err) {
			error = (err as Error).message;
		}
	}

	async function copy(text: string) {
		try {
			await navigator.clipboard.writeText(text);
			toasts.show('Link copied');
		} catch {
			toasts.show(text);
		}
	}

	async function update(p: Publication, body: Partial<PublicationUpdate>, message: string) {
		error = '';
		try {
			await patch(`/publications/${p.id}`, body);
			toasts.show(message);
			load();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function remove(p: Publication) {
		error = '';
		try {
			await del(`/publications/${p.id}`);
			toasts.show(`Unpublished ${label(p)}`);
			load();
		} catch (e) {
			error = (e as Error).message;
		}
	}
</script>

<PageHead title="Publishing" />

<div class="sec">
	<p class="help">
		Your books are private unless you publish them here. Anyone can see what you publish, at its own
		link and on your profile at
		<a class="link" href="/u/{auth.me?.username}" target="_blank" rel="noopener"
			>{profileUrl.replace(/^https?:\/\//, '')}</a
		>, and search engines may index it.
	</p>
	<div class="cards">
		{#each published as p (p.id)}
			<div class="card">
				<div class="top">
					<span class="name">{label(p)}</span><span class="pill warn">Public</span>
				</div>
				<div class="meta">
					{includes(p)} ·
					<span class="mono">/s/{p.token}</span>
				</div>
				<div class="acts">
					<button
						class="btn sm"
						type="button"
						onclick={() => copy(`${location.origin}/s/${p.token}`)}>Copy link</button
					>
					<button
						class="btn sm"
						type="button"
						onclick={() =>
							update(
								p,
								{ include_ratings: !p.include_ratings },
								p.include_ratings ? 'Ratings hidden' : 'Ratings shown'
							)}>{p.include_ratings ? 'Hide ratings' : 'Show ratings'}</button
					>
					<button
						class="btn sm"
						type="button"
						onclick={() =>
							update(
								p,
								{ include_notes: !p.include_notes },
								p.include_notes ? 'Notes hidden' : 'Notes shown'
							)}>{p.include_notes ? 'Hide notes' : 'Show notes'}</button
					>
					<button
						class="btn sm"
						type="button"
						onclick={() =>
							update(p, { new_link: true }, 'New link made. The old link no longer works.')}
						>Make a new link</button
					>
					<button class="btn sm danger-ghost" type="button" onclick={() => remove(p)}
						>Unpublish</button
					>
				</div>
			</div>
		{:else}
			{#if loaded && !error}<p class="help">Nothing published yet.</p>{/if}
		{/each}
	</div>
	{#if creating}
		<form class="card" onsubmit={create}>
			<label class="field"
				>What to publish<select bind:value={kind}>
					{#each kinds as k (k.value)}<option value={k.value} disabled={!!k.off}
							>{k.name}{k.off ? ` (${k.off})` : ''}</option
						>{/each}
				</select></label
			>
			{#if kind === 'library'}
				<label class="field"
					>Library<select bind:value={libraryId}
						>{#each libraries as l (l.id)}<option
								value={l.id}
								disabled={isOut('library', null, l.id)}
								>{l.name}{isOut('library', null, l.id) ? ' (published)' : ''}</option
							>{/each}</select
					></label
				>
			{/if}
			{#if kind === 'tag'}
				<label class="field"
					>Tag<select bind:value={tag}
						>{#each tags as t (t)}<option value={t} disabled={isOut('tag', t)}
								>#{t}{isOut('tag', t) ? ' (published)' : ''}</option
							>{/each}</select
					></label
				>
			{/if}
			<label class="check"
				><input type="checkbox" bind:checked={ratings} /> Include my ratings</label
			>
			<label class="check"><input type="checkbox" bind:checked={notes} /> Include my notes</label>
			<div class="row-end">
				<button class="btn" type="button" onclick={() => (creating = false)}>Cancel</button>
				<button
					class="btn primary"
					type="submit"
					disabled={!available.some((k) => k.value === kind) ||
						(kind === 'tag' && !tag) ||
						(kind === 'library' && !libraryId)}>Publish</button
				>
			</div>
		</form>
	{:else}
		<div class="row-end">
			<button
				class="btn primary"
				type="button"
				disabled={loaded && !available.length}
				onclick={startCreating}>Publish something</button
			>
		</div>
	{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
</div>
