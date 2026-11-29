<script lang="ts">
	// Control icons drawn on a 24-unit grid so they sit exactly centered in
	// round buttons (text glyphs like "+" don't: fonts place them off-center).
	let {
		name,
		size = 16,
		filled = true
	}: {
		name:
			'plus' | 'pause' | 'play' | 'star' | 'check' | 'shelf' | 'up' | 'down' | 'people' | 'library';
		size?: number;
		filled?: boolean;
	} = $props();
</script>

<svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" class="icon">
	{#if name === 'plus'}
		<path
			d="M12 5v14M5 12h14"
			fill="none"
			stroke="currentColor"
			stroke-width="2.4"
			stroke-linecap="round"
		/>
	{:else if name === 'pause'}
		<rect x="6.5" y="5.5" width="4" height="13" rx="1.3" fill="currentColor" />
		<rect x="13.5" y="5.5" width="4" height="13" rx="1.3" fill="currentColor" />
	{:else if name === 'check'}
		<path
			d="M5.5 12.5l4.2 4.2 8.8-9.4"
			fill="none"
			stroke="currentColor"
			stroke-width="2.6"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
	{:else if name === 'up' || name === 'down'}
		<path
			d={name === 'up' ? 'M6 15l6-6 6 6' : 'M6 9l6 6 6-6'}
			fill="none"
			stroke="currentColor"
			stroke-width="2.4"
			stroke-linecap="round"
			stroke-linejoin="round"
		/>
	{:else if name === 'shelf'}
		<g fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round">
			<rect x="4" y="4.5" width="4.2" height="15" rx="1" />
			<rect x="10" y="4.5" width="4.2" height="15" rx="1" />
			<path d="M16 6.2l3-.8 2 13.4-3 .8z" />
		</g>
	{:else if name === 'library'}
		<!-- A library: pediment, three columns, steps. -->
		<g
			fill="none"
			stroke="currentColor"
			stroke-width="2"
			stroke-linecap="round"
			stroke-linejoin="round"
		>
			<path d="M3.5 9 12 4l8.5 5z" />
			<path d="M6.5 12v5.5M12 12v5.5M17.5 12v5.5" />
			<path d="M3.5 20.5h17" />
		</g>
	{:else if name === 'people'}
		<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
			<circle cx="9" cy="8.5" r="3.2" />
			<path d="M3.5 19c.6-3.3 2.8-5 5.5-5s4.9 1.7 5.5 5" />
			<circle cx="16.5" cy="9.5" r="2.6" />
			<path d="M16 14.2c2.4 0 4 1.5 4.5 4.3" />
		</g>
	{:else if name === 'star'}
		<path
			d="M12 3.6l2.6 5.3 5.8.85-4.2 4.1 1 5.8L12 16.9l-5.2 2.75 1-5.8-4.2-4.1 5.8-.85z"
			fill={filled ? 'currentColor' : 'none'}
			stroke="currentColor"
			stroke-width="1.6"
			stroke-linejoin="round"
		/>
	{:else}
		<!-- The triangle's centroid, not its box, sits at the center. -->
		<path
			d="M8.5 5.8v12.4a1 1 0 0 0 1.5.86l10-6.2a1 1 0 0 0 0-1.72l-10-6.2a1 1 0 0 0-1.5.86z"
			fill="currentColor"
		/>
	{/if}
</svg>

<style>
	.icon {
		display: block;
		flex: none;
	}
</style>
