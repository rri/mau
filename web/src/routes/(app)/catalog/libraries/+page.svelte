<script lang="ts">
	// Catalog › Libraries: the reader's libraries, and a new one.
	import { goto } from '$app/navigation';
	import { post } from '#lib/api/client.ts';
	import type { LibraryRow } from '#lib/api/generated/LibraryRow.ts';
	import { library } from '#lib/library.svelte.ts';
	import { librariesOf } from '#lib/libraries.ts';
	import { plural } from '#lib/derive.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import Breadcrumbs from '#lib/components/Breadcrumbs.svelte';
	import LibraryName from '#lib/components/LibraryName.svelte';

	const libraries = $derived(librariesOf(library.view));
	/** Books in each library. */
	const counts = $derived.by(() => {
		const n = new Map<string, number>();
		for (const b of library.view.books.values())
			if (!b.deleted) for (const l of b.library_ids) n.set(l, (n.get(l) ?? 0) + 1);
		return n;
	});

	let name = $state('');
	let error = $state('');
	let busy = $state(false);

	async function create(e: SubmitEvent) {
		e.preventDefault();
		error = '';
		busy = true;
		try {
			const made = await post<LibraryRow>('/libraries', { name });
			await library.sync();
			toasts.show(`Created ${made.name}`);
			name = '';
			goto(`/catalog/libraries/${made.id}`);
		} catch (err) {
			error = (err as Error).message;
		} finally {
			busy = false;
		}
	}
</script>

<header class="page-head">
	<Breadcrumbs items={[{ label: 'Catalog', href: '/catalog' }, { label: 'Libraries' }]} />
	<h1>Libraries</h1>
</header>

<div class="sec">
	{#if !library.ready}
		<p class="help">Loading your library…</p>
	{:else}
		<ul class="cards plain">
			{#each libraries as l (l.id)}
				<li>
					<a class="card row" href="/catalog/libraries/{l.id}">
						<span class="top">
							<span class="name"><LibraryName library={l} /></span>
							{#if l.default}<span class="pill acc">Default</span>{/if}
						</span>
						<span class="meta">{plural(counts.get(l.id) ?? 0, 'book', 'books')}</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
</div>

<form class="sec" onsubmit={create}>
	<h2>New library</h2>
	<label class="field"
		>Name<input
			bind:value={name}
			maxlength="60"
			placeholder="e.g. Household"
			disabled={!library.online}
		/></label
	>
	{#if !library.online}<p class="help">Libraries need a connection.</p>{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
	<div class="row-end">
		<button class="btn primary" type="submit" disabled={busy || !library.online || !name.trim()}
			>Create library</button
		>
	</div>
</form>

<style>
	.plain {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.row {
		display: grid;
		gap: 4px;
		color: inherit;
		text-decoration: none;
	}
	@media (hover: hover) {
		.row:hover .name {
			text-decoration: underline;
			text-underline-offset: 2px;
		}
	}
</style>
