<script lang="ts">
	import { goto } from '$app/navigation';
	import { del, patch } from '#lib/api/client.ts';
	import type { Me } from '#lib/api/generated/Me.ts';
	import { withReauth } from '#lib/confirm.svelte.ts';
	import { auth } from '#lib/auth.svelte.ts';
	import { library } from '#lib/library.svelte.ts';
	import { modal } from '#lib/modal.ts';
	import { setAppearance, storedAppearance, type Appearance } from '#lib/theme.ts';
	import { toasts } from '#lib/toast.svelte.ts';
	import PageHead from '#lib/components/PageHead.svelte';
	import { DEFAULT_WARNING, defaultLibrary, librariesOf } from '#lib/libraries.ts';
	import AskDialog from '#lib/components/AskDialog.svelte';

	const me = auth.me!;
	let displayName = $state(me.display_name);
	let bio = $state(me.bio);
	let username = $state(me.username);
	let timeZone = $state(me.time_zone);
	let appearance = $state<Appearance>(storedAppearance());
	let error = $state('');
	let busy = $state(false);

	const zones = (() => {
		try {
			return Intl.supportedValuesOf('timeZone');
		} catch {
			return [me.time_zone];
		}
	})();
	const deviceZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = '';
		try {
			const old = auth.me!.username;
			const updated = await withReauth(() =>
				patch<Me>('/account', { display_name: displayName, bio, time_zone: timeZone, username })
			);
			auth.setMe(updated);
			toasts.show(
				updated.username !== old
					? `Username changed. @${old} stays reserved for you for 30 days.`
					: 'Saved'
			);
		} catch (err) {
			error = (err as Error).message;
		} finally {
			busy = false;
		}
	}

	// ---- Default library ----------------------------------------------------
	const libraries = $derived(librariesOf(library.view));
	const defaultId = $derived(defaultLibrary(library.view)?.id ?? '');
	let libError = $state('');
	/** The library chosen, waiting for the confirmation. */
	let making = $state<string | null>(null);
	let picker: HTMLSelectElement | undefined = $state();
	function chooseDefault(e: Event) {
		making = (e.currentTarget as HTMLSelectElement).value;
	}
	function keepDefault() {
		making = null;
		if (picker) picker.value = defaultId;
	}
	async function setDefault() {
		const id = making ?? '';
		making = null;
		libError = '';
		try {
			await patch(`/libraries/${id}`, { default: true });
			await library.sync();
			toasts.show(
				`${library.view.libraries.get(id)?.name ?? 'That library'} is your default library`
			);
		} catch (err) {
			libError = (err as Error).message;
		}
	}

	// ---- Delete account -----------------------------------------------------
	let deleting = $state(false);
	let confirmName = $state('');
	let deleteError = $state('');

	async function deleteAccount() {
		deleteError = '';
		if (confirmName.trim().toLowerCase() !== auth.me?.username) {
			deleteError = "The username didn't match. Nothing was deleted.";
			return;
		}
		try {
			await withReauth(() => del('/account', { username: confirmName.trim().toLowerCase() }));
			await library.wipe();
			auth.clear();
			goto('/signin', { replaceState: true });
		} catch (err) {
			deleteError = (err as Error).message;
		}
	}
</script>

<PageHead title="Account" />

<form class="sec" onsubmit={save}>
	<h2>Profile</h2>
	<label class="field">Display name<input bind:value={displayName} /></label>
	<label class="field"
		>Short bio (shown on your public profile)<textarea bind:value={bio} rows="3" maxlength="280"
		></textarea></label
	>
	<p class="help">
		Line breaks are kept. Markdown works: *italic*, **bold**, `code`, [links](https://…) and lists.
	</p>
	<label class="field"
		>Username<input bind:value={username} autocapitalize="none" spellcheck="false" /></label
	>
	<p class="help">
		3–30 characters: a–z, 0–9, _ and -. If you change it, your profile moves to the new address
		right away and the old address stops working. Links to what you publish keep working. Your old
		username stays reserved for you for 30 days.
	</p>
	<label class="field"
		>Time zone (decides what counts as "today")
		<select bind:value={timeZone}
			>{#each zones as z (z)}<option>{z}</option>{/each}</select
		></label
	>
	{#if deviceZone && deviceZone !== timeZone}
		<p class="help">
			This device is set to {deviceZone}.
			<button class="link" type="button" onclick={() => (timeZone = deviceZone)}
				>Use {deviceZone}</button
			>
		</p>
	{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
	<div class="row-end"><button class="btn primary" type="submit" disabled={busy}>Save</button></div>
</form>

<div class="sec">
	<h2>Default library</h2>
	<label class="field"
		>New books go to<select
			bind:this={picker}
			value={defaultId}
			onchange={chooseDefault}
			disabled={!library.online}
		>
			{#each libraries as l (l.id)}<option value={l.id}>{l.name}</option>{/each}
		</select></label
	>
	{#if !library.online}<p class="help">Changing it needs a connection.</p>{/if}
	{#if libError}<p class="error" role="alert">{libError}</p>{/if}
</div>
{#if making}
	<AskDialog
		title="Make {library.view.libraries.get(making)?.name ?? 'it'} your default library?"
		text={DEFAULT_WARNING}
		action="Make default"
		onconfirm={setDefault}
		oncancel={keepDefault}
	/>
{/if}

<div class="sec">
	<h2>Appearance (this device)</h2>
	<div class="radio-list">
		{#each [['system', 'Match the system'], ['light', 'Light'], ['dark', 'Dark']] as [v, label] (v)}
			<label class="radio"
				><input
					type="radio"
					name="appearance"
					value={v}
					checked={appearance === v}
					onchange={() => {
						appearance = v as Appearance;
						setAppearance(appearance);
					}}
				/><span>{label}</span></label
			>
		{/each}
	</div>
</div>

<div class="sec">
	<h2>Delete account</h2>
	<p class="help">
		Deletes your account and everything in it: books, readings, ratings, notes, copies, tags, and
		what you publish. This can't be undone.
	</p>
	<div class="row-end">
		<a class="btn" href="/settings/import">Export my data first</a>
		<button class="btn danger-ghost" type="button" onclick={() => (deleting = true)}
			>Delete account…</button
		>
	</div>
</div>

{#if deleting}
	<div class="dialog-back" role="presentation">
		<div
			class="dialog"
			role="dialog"
			aria-modal="true"
			aria-labelledby="del-h"
			use:modal={() => (deleting = false)}
		>
			<h3 id="del-h">Delete your account?</h3>
			<p>
				Everything in it is deleted right away and can't be recovered. You'll confirm with your
				password.
			</p>
			<label class="field"
				>Type your username, {auth.me?.username}, to confirm<input
					bind:value={confirmName}
					autocapitalize="none"
				/></label
			>
			{#if deleteError}<p class="error" role="alert">{deleteError}</p>{/if}
			<div class="row-end">
				<button class="btn" type="button" onclick={() => (deleting = false)}>Cancel</button>
				<button class="btn danger" type="button" onclick={deleteAccount}>Delete</button>
			</div>
		</div>
	</div>
{/if}

<style>
	textarea {
		resize: vertical;
	}
</style>
