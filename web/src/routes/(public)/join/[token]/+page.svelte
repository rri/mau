<script lang="ts">
	// An invite to co-own a library, opened from its link. As with "Sign in
	// with mau": signed out, sign in first and come back; then which account;
	// then accept or decline (declining ends the link).
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { onMount } from 'svelte';
	import { get, post } from '#lib/api/client.ts';
	import type { JoinedLibrary } from '#lib/api/generated/JoinedLibrary.ts';
	import type { LibraryInviteInfo } from '#lib/api/generated/LibraryInviteInfo.ts';
	import { auth } from '#lib/auth.svelte.ts';
	import { plural } from '#lib/derive.ts';
	import { library } from '#lib/library.svelte.ts';
	import { toasts } from '#lib/toast.svelte.ts';

	const token = $derived(page.params.token ?? '');
	const here = $derived(`/join/${encodeURIComponent(token)}`);

	let info = $state<LibraryInviteInfo | null>(null);
	let step = $state<'account' | 'answer'>('account');
	let error = $state('');
	let declined = $state(false);
	let busy = $state(false);

	onMount(async () => {
		if (!auth.me) {
			goto(`/signin?next=${encodeURIComponent(here)}`, { replaceState: true });
			return;
		}
		try {
			info = await get<LibraryInviteInfo>(`/joins/${encodeURIComponent(token)}`);
		} catch (e) {
			error = (e as Error).message;
		}
	});

	/** Signs out here (keeping the link) and signs in as someone else. */
	async function otherAccount() {
		try {
			await post('/auth/logout');
		} catch {
			// Offline: the invite can't be answered anyway.
		}
		await library.wipe();
		auth.clear();
		goto(`/signin?next=${encodeURIComponent(here)}`, { replaceState: true });
	}

	async function accept() {
		busy = true;
		error = '';
		try {
			const r = await post<JoinedLibrary>(`/joins/${encodeURIComponent(token)}/accept`);
			await library.sync();
			toasts.show(`You now co-own ${info?.library_name ?? 'the library'}`);
			goto(`/catalog/libraries/${r.library_id}`, { replaceState: true });
		} catch (e) {
			error = (e as Error).message;
			busy = false;
		}
	}

	async function decline() {
		busy = true;
		error = '';
		try {
			await post(`/joins/${encodeURIComponent(token)}/decline`);
			declined = true;
		} catch (e) {
			error = (e as Error).message;
		} finally {
			busy = false;
		}
	}

	const from = $derived(info?.invited_by?.display_name ?? 'Someone');
	const others = $derived(
		(info?.owners ?? []).filter((o) => !o.me).map((o) => `${o.display_name} (@${o.username})`)
	);
	const ended = $derived(
		info?.state === 'expired'
			? 'This invite has expired'
			: info?.state === 'accepted'
				? 'This invite has already been used'
				: info?.state === 'declined'
					? 'This invite was declined'
					: info?.state === 'revoked'
						? 'This invite was revoked'
						: ''
	);
</script>

{#if declined}
	<h1>Invite declined</h1>
	<p class="help center">The link no longer works.</p>
	<div class="links"><a class="link" href="/">Go to Home</a></div>
{:else if info?.already_owner}
	<h1>You already own {info.library_name}</h1>
	<div class="links">
		<a class="link" href="/catalog/libraries/{info.library_id}">Open {info.library_name}</a>
	</div>
{:else if info && ended}
	<h1>{ended}</h1>
	<p class="help center">Ask {from} for a new one.</p>
	<div class="links"><a class="link" href="/">Go to Home</a></div>
{:else if info}
	{#if step === 'account'}
		<h1>Join a library</h1>
		<p class="lead"><b>{from}</b> invites you to co-own <b>{info.library_name}</b>.</p>
		<div class="who">
			<span class="label">Signed in as</span>
			<b>{auth.me?.display_name}</b>
			<span class="help">@{auth.me?.username}</span>
		</div>
		<button class="btn primary big" type="button" onclick={() => (step = 'answer')}
			>Continue as {auth.me?.display_name}</button
		>
		<div class="links">
			<button class="link" type="button" onclick={otherAccount}>Use another account</button>
		</div>
	{:else}
		<h1>Co-own {info.library_name}?</h1>
		<div class="lib">
			<b>{info.library_name}</b>
			<span class="help">{plural(Number(info.books), 'book', 'books')}</span>
			{#if others.length}<span class="help">Owned by {others.join(', ')}</span>{/if}
		</div>
		<p class="help">
			Its books join your catalog. Your readings, ratings, notes and tags stay private.
		</p>
		{#if error}<p class="error" role="alert">{error}</p>{/if}
		<div class="choices">
			<button class="btn" type="button" disabled={busy} onclick={decline}>Decline</button>
			<button class="btn primary" type="button" disabled={busy} onclick={accept}>Accept</button>
		</div>
		<div class="links">
			<button class="link" type="button" onclick={() => (step = 'account')}>Back</button>
		</div>
	{/if}
{:else if error}
	<h1>Join a library</h1>
	<p class="error" role="alert">{error}</p>
{:else}
	<h1>Join a library</h1>
	<p class="help center" role="status">Checking the invite…</p>
{/if}

<style>
	.lead,
	.center {
		text-align: center;
		text-wrap: balance;
	}
	.lead b,
	.who b,
	.lib b {
		font-weight: 600;
	}
	.who,
	.lib {
		display: grid;
		justify-items: center;
		gap: 2px;
		padding: 12px;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--bg);
		text-align: center;
	}
	.who .label {
		font-size: 13px;
		color: var(--muted);
	}
	.choices {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 8px;
	}
</style>
