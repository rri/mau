// Joining a library from an invite link (spec §5a): sign in first, choose
// the account, then accept or decline.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import Join from './join/[token]/+page.svelte';
import { library } from '#lib/library.svelte.ts';
import { toasts } from '#lib/toast.svelte.ts';
import { at, nav } from '../../test/app-mocks.ts';
import { mockApi, signIn, signOut } from '../../test/fixtures.ts';

const fail = (message: string, status: number) =>
	new Response(JSON.stringify({ error: 'x', message }), { status });

const info = (over: object = {}) => ({
	library_id: 'house',
	library_name: 'Household',
	invited_by: { username: 'priya', display_name: 'Priya', me: false },
	owners: [{ username: 'priya', display_name: 'Priya', me: false }],
	books: 12,
	state: 'pending',
	expires_at: 0,
	already_owner: false,
	...over
});

beforeEach(() => {
	signIn();
	at('/join/t1', { token: 't1' });
	vi.spyOn(library, 'sync').mockResolvedValue();
});

describe('Join a library', () => {
	it('LIB-09 signed out, it sends the reader to sign in and back', () => {
		signOut();
		mockApi({});
		render(Join);
		expect(nav.goto).toHaveBeenCalledWith('/signin?next=%2Fjoin%2Ft1', { replaceState: true });
	});

	it('LIB-09 which account, then accepting: the reader co-owns it', async () => {
		const fetch = mockApi({
			'GET /joins/t1': info(),
			'POST /joins/t1/accept': { library_id: 'house' }
		});
		render(Join);
		expect(await screen.findByText(/invites you to co-own/)).toHaveTextContent(
			'Priya invites you to co-own Household.'
		);
		expect(screen.getByText('@rri')).toBeInTheDocument();
		await userEvent.click(screen.getByRole('button', { name: 'Continue as R. Reader' }));
		expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Co-own Household?');
		expect(screen.getByText('12 books')).toBeInTheDocument();
		expect(screen.getByText('Owned by Priya (@priya)')).toBeInTheDocument();
		await userEvent.click(screen.getByRole('button', { name: 'Accept' }));
		expect(fetch.mock.calls.some(([u]) => String(u).endsWith('/api/joins/t1/accept'))).toBe(true);
		expect(library.sync).toHaveBeenCalled();
		expect(toasts.current?.message).toBe('You now co-own Household');
		expect(nav.goto).toHaveBeenCalledWith('/catalog/libraries/house', { replaceState: true });
	});

	it('LIB-09 declining ends the link', async () => {
		mockApi({ 'GET /joins/t1': info(), 'POST /joins/t1/decline': { ok: true } });
		render(Join);
		await userEvent.click(await screen.findByRole('button', { name: 'Continue as R. Reader' }));
		await userEvent.click(screen.getByRole('button', { name: 'Decline' }));
		expect(
			await screen.findByRole('heading', { level: 1, name: 'Invite declined' })
		).toBeInTheDocument();
		expect(screen.getByText('The link no longer works.')).toBeInTheDocument();
	});

	it('LIB-09 an ended link says so; an owner is sent to the library', async () => {
		mockApi({ 'GET /joins/t1': info({ state: 'expired' }) });
		const { unmount } = render(Join);
		expect(
			await screen.findByRole('heading', { level: 1, name: 'This invite has expired' })
		).toBeInTheDocument();
		expect(screen.getByText('Ask Priya for a new one.')).toBeInTheDocument();
		expect(screen.queryByRole('button', { name: 'Accept' })).toBeNull();
		unmount();
		mockApi({ 'GET /joins/t1': info({ already_owner: true }) });
		render(Join);
		expect(await screen.findByRole('link', { name: 'Open Household' })).toHaveAttribute(
			'href',
			'/catalog/libraries/house'
		);
	});

	it('LIB-09 an unknown link, or a refusal, shows the server’s message', async () => {
		mockApi({ 'GET /joins/t1': fail('This invite link doesn’t work. Ask for a new one.', 404) });
		render(Join);
		expect(await screen.findByRole('alert')).toHaveTextContent(
			'This invite link doesn’t work. Ask for a new one.'
		);
	});
});
