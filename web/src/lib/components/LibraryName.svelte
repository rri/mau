<script lang="ts">
	// A library's name, marked when it's shared: a people icon and "with …",
	// so nobody adds to (or takes from) a shared library by mistake.
	import type { LibraryRow } from '#lib/api/generated/LibraryRow.ts';
	import { withWhom } from '#lib/libraries.ts';
	import Icon from './Icon.svelte';

	let { library }: { library: LibraryRow } = $props();
	const shared = $derived(withWhom(library));
</script>

<span class="lib"
	>{library.name}{#if shared}<span class="shared"
			><Icon name="people" size={14} /><span>{shared}</span></span
		>{/if}</span
>

<style>
	.lib {
		display: inline-flex;
		align-items: center;
		flex-wrap: wrap;
		gap: 2px 6px;
	}
	.shared {
		display: inline-flex;
		align-items: center;
		gap: 3px;
		color: var(--muted);
		font-size: 0.92em;
	}
</style>
