<script lang="ts">
	// A question before going ahead: a title, a line or two, Cancel and the
	// action. Escape or a click outside cancels.
	import { modal } from '../modal.ts';

	let {
		title,
		text,
		action,
		onconfirm,
		oncancel
	}: {
		title: string;
		text: string;
		/** The button going ahead ("Make default"). */
		action: string;
		onconfirm: () => void;
		oncancel: () => void;
	} = $props();
	const id = `ask-${Math.random().toString(36).slice(2, 8)}`;
</script>

<div class="dialog-back" role="presentation">
	<div class="dialog" role="dialog" aria-modal="true" aria-labelledby={id} use:modal={oncancel}>
		<h3 {id}>{title}</h3>
		<p>{text}</p>
		<div class="row-end">
			<button class="btn" type="button" onclick={oncancel}>Cancel</button>
			<button class="btn primary" type="button" onclick={onconfirm}>{action}</button>
		</div>
	</div>
</div>
