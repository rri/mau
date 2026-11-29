<script lang="ts" generics="T extends string">
	// A dropdown of checkboxes: a button saying what's chosen ("All
	// libraries", one name, or "2 libraries"), opening a list to tick.
	import type { Snippet } from 'svelte';

	let {
		label,
		options,
		selected = $bindable(),
		all,
		some,
		item
	}: {
		/** The button's accessible name, e.g. "Libraries". */
		label: string;
		options: { value: T; name: string }[];
		selected: T[];
		/** Shown when everything is chosen ("All libraries"). */
		all: string;
		/** Shown for several but not all ("2 libraries"). */
		some: (n: number) => string;
		/** How an option shows in the list (its name, by default). */
		item?: Snippet<[{ value: T; name: string }]>;
	} = $props();

	let open = $state(false);
	let root: HTMLElement | undefined = $state();

	const summary = $derived(
		selected.length === options.length
			? all
			: selected.length === 1
				? (options.find((o) => o.value === selected[0])?.name ?? '')
				: selected.length === 0
					? 'None'
					: some(selected.length)
	);

	function toggle(v: T) {
		selected = selected.includes(v) ? selected.filter((x) => x !== v) : [...selected, v];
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
<div class="ms" bind:this={root} onkeydown={onKey}>
	<button
		type="button"
		class="trigger"
		aria-haspopup="true"
		aria-expanded={open}
		aria-label="{label}: {summary}"
		onclick={() => (open = !open)}
		><span>{summary}</span><svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true"
			><path
				d="M3 4.5l3 3 3-3"
				fill="none"
				stroke="currentColor"
				stroke-width="1.6"
				stroke-linecap="round"
			/></svg
		></button
	>
	{#if open}
		<div class="pop" role="group" aria-label={label}>
			{#each options as o (o.value)}
				<label class="opt"
					><input
						type="checkbox"
						checked={selected.includes(o.value)}
						onchange={() => toggle(o.value)}
					/>{#if item}{@render item(o)}{:else}{o.name}{/if}</label
				>
			{/each}
		</div>
	{/if}
</div>

<style>
	.ms {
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
	.trigger span {
		max-width: 14em;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.pop {
		position: absolute;
		z-index: 5;
		top: calc(100% + 4px);
		left: 0;
		min-width: 200px;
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
</style>
