<script lang="ts">
	import { onMount } from 'svelte';
	import { del, get, patch, post } from '#lib/api/client.ts';
	import type { NewPublication } from '#lib/api/generated/NewPublication.ts';
	import type { Publication } from '#lib/api/generated/Publication.ts';
	import type { PublicationUpdate } from '#lib/api/generated/PublicationUpdate.ts';
	import { auth } from '#lib/auth.svelte.ts';
	import { liveBooks } from '#lib/derive.ts';
	import { library } from '#lib/library.svelte.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import PageHead from '#lib/components/PageHead.svelte';

	let published = $state<Publication[]>([]);
	let loaded = $state(false);
	let error = $state('');
	let creating = $state(false);
	let kind = $state('finished');
	let tag = $state('');
	let ratings = $state(false);
	let notes = $state(false);

	const tags = $derived(
		[...new Set(liveBooks(library.view).flatMap((b) => b.tags))].sort((a, b) => a.localeCompare(b))
	);
	// A tag starts on the first tag, so what's shown is what's sent.
	$effect(() => {
		if (kind === 'tag' && !tags.includes(tag)) tag = tags[0] ?? '';
	});
	const profileUrl = `${location.origin}/u/${auth.me?.username}`;
	const label = (p: Publication) =>
		p.kind === 'finished'
			? 'Finished books'
			: p.kind === 'active'
				? 'Currently reading'
				: p.kind === 'catalog'
					? 'Whole catalog'
					: `#${p.tag}`;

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
		kind = 'finished';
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
					<option value="finished">Finished books</option>
					<option value="active">Currently reading</option>
					<option value="tag" disabled={!tags.length}
						>{tags.length ? 'A tag…' : 'A tag… (no tags yet)'}</option
					>
					<option value="catalog">Whole catalog</option>
				</select></label
			>
			{#if kind === 'tag'}
				<label class="field"
					>Tag<select bind:value={tag}
						>{#each tags as t (t)}<option value={t}>#{t}</option>{/each}</select
					></label
				>
			{/if}
			<label class="check"
				><input type="checkbox" bind:checked={ratings} /> Include my ratings</label
			>
			<label class="check"><input type="checkbox" bind:checked={notes} /> Include my notes</label>
			<p class="help">Ratings and notes show on each book's own page.</p>
			<div class="row-end">
				<button class="btn" type="button" onclick={() => (creating = false)}>Cancel</button>
				<button class="btn primary" type="submit" disabled={kind === 'tag' && !tag}>Publish</button>
			</div>
		</form>
	{:else}
		<div class="row-end">
			<button class="btn primary" type="button" onclick={startCreating}>Publish something</button>
		</div>
	{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
</div>
