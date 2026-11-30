// The signed-in app in real Firefox against a real server: reading, the book
// page, breadcrumbs, adding, publishing, every page loading without console
// errors, and axe accessibility checks in light and dark at two widths.

import { createHash } from 'node:crypto';
import { NETWORK, openBrowser, sleep, startServer, steps } from './harness.mjs';

export async function run() {
	console.log('App (seeded library):');
	const server = await startServer();
	const token = server.seedReader();
	const b = await openBrowser();
	const { page, until, gone, click, type, text } = b;
	const { step, skip, done } = steps('App');
	const go = async (path, waitFor) => {
		await page.goto(server.base + path);
		if (waitFor) await until(waitFor);
	};
	// Firefox takes a cookie only for a site that's open.
	await page.goto(server.base + '/api/health');
	await page.setCookie({ name: 'mau_session', value: token, domain: 'localhost', path: '/' });

	try {
		await go('/reading', 'The Left Hand of Darkness');

		await step('Reading: start a never-read book after giving its pages', async () => {
			await click('button[aria-label="Start Station Eleven"]');
			await until('How many pages does your copy have?');
			await click('button', 'Catalog lists 333 pages');
			await click('button', 'Start reading');
			await until('Started Station Eleven');
			await until('page 0 of 333');
		});

		await step('Reading: edit pages inline, Enter saves', async () => {
			await click('button[aria-label^="Edit progress, now page 140 of 304"]');
			await type('input[aria-label="Current page"]', '120');
			await page.keyboard.press('Enter');
			await until('Moved back to page 120');
			await until('page 120 of 304');
		});

		await step('Reading: pause, then Undo', async () => {
			await click('button[aria-label="Pause Middlemarch"]');
			await until('Shelved Middlemarch');
			await click('.toast button', 'Undo');
			await page.waitForSelector('button[aria-label="Pause Middlemarch"]', { timeout: 3000 });
		});

		await step('Reading: dragging the progress slider moves the book on', async () => {
			const sel = '[role=slider][aria-label="Progress in Middlemarch"]';
			const before = Number(await page.$eval(sel, (e) => e.getAttribute('aria-valuenow')));
			const box = await (await page.$(sel)).boundingBox();
			const y = box.y + box.height / 2;
			await page.mouse.move(box.x + box.width * 0.1, y);
			await page.mouse.down();
			await page.mouse.move(box.x + box.width * 0.4, y, { steps: 5 });
			await page.mouse.move(box.x + box.width * 0.6, y, { steps: 5 });
			// While dragging, the page number follows and nothing is saved yet.
			// The thumb's centre runs from 7px in to 7px short of the ends.
			const want = Math.round((880 * (box.width * 0.6 - 7)) / (box.width - 14));
			const live = await page.$eval(sel, (e) => e.closest('li').textContent);
			const shown = Number(/page (\d+) of 880/.exec(live)?.[1]);
			if (Math.abs(shown - want) > 2) throw new Error(`live page ${shown}, wanted ~${want}`);
			if (await page.$('.toast')) throw new Error('saved before release');
			await page.mouse.up();
			await until(`Moved to page ${shown}`);
			const after = Number(await page.$eval(sel, (e) => e.getAttribute('aria-valuenow')));
			if (after <= before) throw new Error(`${before} → ${after}`);
			await click('.toast button', 'Undo');
			await sleep(300);
		});

		await step(
			'Reading: the slider’s End key finishes the book and it leaves the list',
			async () => {
				const sel = '[role=slider][aria-label="Progress in A Wizard of Earthsea"]';
				await page.focus(sel);
				await page.keyboard.press('End');
				await page.$eval(sel, (e) => e.blur());
				await until('Finished A Wizard of Earthsea');
				await sleep(300);
				if (await page.$(sel)) throw new Error('still listed');
			}
		);

		await step('Reading: search', async () => {
			await type('input[type=search]', 'eliot');
			await until('Clear search');
			if ((await page.$$('ul.list > li')).length !== 1) throw new Error('search did not filter');
			await click('button', 'Clear search');
		});

		await step('Changes survive a reload (synced to the server)', async () => {
			await sleep(1500);
			await page.reload();
			await until('page 120 of 304');
			const r = server.sql(
				"SELECT pos FROM readings r JOIN books b ON b.id = r.book_id JOIN works w ON w.id = b.work_id WHERE w.title = 'The Left Hand of Darkness' AND r.finished_on IS NULL"
			);
			if (r[0]?.pos !== 120) throw new Error(`server has ${JSON.stringify(r)}`);
		});

		await step('Breadcrumbs: a book opened from Home leads back to Home', async () => {
			await go('/', 'Pick up where you left off');
			await click('a.t');
			await until('Reading activity');
			const trail = await page.$eval('nav.crumbs ol', (e) =>
				e.innerText.replace(/\s+/g, ' ').trim()
			);
			if (!trail.startsWith('Home')) throw new Error(trail);
			await click('nav.crumbs ol a', 'Home');
			await until('Pick up where you left off');
			if (new URL(page.url()).pathname !== '/') throw new Error(page.url());
		});

		await step('Book page: rating, notes save, tags, copy', async () => {
			await go('/catalog', 'books');
			await type('input[type=search]', 'piranesi');
			await sleep(200);
			await click('a.item', 'Piranesi');
			await until('Reading activity');
			await click('button[aria-label="4 stars"]');
			await type('textarea', 'A house of endless halls.');
			await until('Saved', 4000);
			await page.type('input[aria-label="Add tag"]', 'labyrinths');
			await page.keyboard.press('Enter');
			await until('labyrinths');
			await click('button', '+ Add copy');
			await type('input[placeholder="e.g. Office, top shelf"]', 'Hall shelf');
			await click('form button[type=submit]', 'Add copy');
			await until('Hall shelf');
			await page.reload();
			await until('Hall shelf');
			const notes = await page.$eval('textarea', (e) => e.value);
			if (notes !== 'A house of endless halls.') throw new Error(`notes: ${notes}`);
		});

		await step('Book page: Escape closes the remove dialog and nothing is removed', async () => {
			// Out of its only library, from the libraries picker under the title.
			await click('.lp .trigger');
			await click('.lp .opt', 'Personal Library');
			await until('Remove this book from your catalog?');
			await page.keyboard.press('Escape');
			await b.gone('Remove this book from your catalog?');
		});

		await step('Book page: removing returns to the catalog with a toast', async () => {
			await click('.lp .trigger');
			await click('.lp .opt', 'Personal Library');
			await page.click('.dialog .btn.danger');
			await until('Removed Piranesi from Personal Library');
			// The toast shows as the navigation starts; give it a moment to land.
			for (let i = 0; i < 30 && new URL(page.url()).pathname !== '/catalog'; i++) await sleep(100);
			if (new URL(page.url()).pathname !== '/catalog') throw new Error(page.url());
		});

		await step('Libraries: make one, put a book in it too, leave it; the book stays', async () => {
			await go('/catalog/libraries', 'Personal Library');
			await type('form input', 'Office');
			await click('button', 'Create library');
			await until('Created Office');
			const [office] = server.sql("SELECT id FROM libraries WHERE name = 'Office'");
			const [book] = server.sql(
				"SELECT b.id FROM books b JOIN works w ON w.id = b.work_id WHERE w.title = 'Station Eleven'"
			);
			await go(`/catalog/${book.id}`, 'Station Eleven');
			await click('.lp .trigger');
			await click('.lp .opt', 'Office');
			await until('Added Station Eleven to Office');
			// Synced: the server has it in Office too.
			for (let i = 0; ; i++) {
				const [held] = server.sql(
					'SELECT COUNT(*) AS n FROM holdings h JOIN books b ON b.work_id = h.work_id WHERE b.id = ? AND h.library_id = ? AND h.deleted = 0',
					book.id,
					office.id
				);
				if (held.n === 1) break;
				if (i > 50) throw new Error('never reached the server');
				await sleep(100);
			}
			// Leaving, copying no books: Station Eleven is in the Personal
			// Library too, so it stays.
			await go(`/catalog/libraries/${office.id}`, 'Leave library…');
			await click('button', 'Leave library…');
			await page.click('.dialog input[name=copy][value=false]');
			await until('No book will be lost from your catalog');
			await page.click('.dialog .btn.danger');
			await until('Left Office');
			const left = server.sql("SELECT COUNT(*) AS n FROM libraries WHERE name = 'Office'");
			if (left[0].n !== 0) throw new Error('Office still there');
			await go(`/catalog/${book.id}`, 'Station Eleven');
			await gone('Office');
		});

		await step(
			'Co-owning: an invite link; another reader signs in, accepts, and has the books',
			async () => {
				// rri: a Household with Station Eleven in it, and a link for Juno.
				const house = await page.evaluate(async () => {
					const r = await fetch('/api/libraries', {
						method: 'POST',
						headers: { 'content-type': 'application/json', 'x-requested-with': 'mau' },
						body: JSON.stringify({ name: 'Household' })
					});
					return (await r.json()).id;
				});
				const [book] = server.sql(
					"SELECT b.id FROM books b JOIN works w ON w.id = b.work_id WHERE w.title = 'Station Eleven'"
				);
				await go(`/catalog/${book.id}`, 'Station Eleven');
				await click('.lp .trigger');
				await click('.lp .opt', 'Household');
				await until('Added Station Eleven to Household');
				await go(`/catalog/libraries/${house}`, 'Create invite link');
				await type('.inv-form input', 'Juno');
				await click('button', 'Create invite link');
				await until('Expires in 6 days');
				const [inv] = server.sql('SELECT token FROM library_invites WHERE note = ?', 'Juno');
				// Juno, signed out, opens it: sign in first, then back.
				await page.deleteCookie({ name: 'mau_session', domain: 'localhost' });
				await go(`/join/${inv.token}`, 'Sign in to answer your invite to a library.');
				const juno = 'browser-test-juno';
				server.sql(
					"INSERT INTO users (id, username, display_name, bio, time_zone, is_admin, created_at) VALUES ('u2', 'juno', 'Juno', '', 'Europe/Berlin', 0, 0)"
				);
				server.sql(
					"INSERT INTO sessions (id, token_hash, user_id, device, created_at, last_seen_at, expires_at, reauth_at) VALUES ('s2', ?, 'u2', 'Firefox', 0, 0, 9999999999999, 9999999999999)",
					createHash('sha256').update(juno).digest('base64url')
				);
				await page.setCookie({ name: 'mau_session', value: juno, domain: 'localhost', path: '/' });
				await go(`/join/${inv.token}`, 'R. Reader invites you to co-own Household.');
				await click('button', 'Continue as Juno');
				await until('Co-own Household?');
				await click('button', 'Accept');
				await until('You now co-own Household');
				await go('/catalog', 'Station Eleven');
				await until('Household');
				// Back to rri: Juno is an owner now; the link is used.
				await page.setCookie({ name: 'mau_session', value: token, domain: 'localhost', path: '/' });
				await go(`/catalog/libraries/${house}`, 'Accepted by Juno');
				await until('Juno @juno');
			}
		);

		await step('Add: enter a book by hand (private), then find it in the catalog', async () => {
			await go('/add');
			await click('button', 'Enter it manually');
			await type('form input', 'Browser Test Zine');
			const inputs = await page.$$('form input');
			await inputs[1].type('Various');
			await click('button', 'Continue');
			await sleep(600);
			if ((await text()).includes('Is it one of these?')) await click('button', 'No, add my book');
			await until('to Personal Library, at the top of your shelved books');
			await go('/catalog', 'books');
			await until('Browser Test Zine');
		});

		if (NETWORK)
			await step('Add: search Open Library and add a book with a copy', async () => {
				await go('/add');
				await type('input[type=search]', 'the lathe of heaven');
				await page.keyboard.press('Enter');
				await until('The Lathe of Heaven', 20_000);
				await click('button.result', 'The Lathe of Heaven');
				await until('I own a copy');
				await click('.toggle input[type=checkbox]');
				await click('button', 'Add to my list');
				await until('to the top of your shelved books', 20_000);
			});
		else skip('Add: search Open Library', 'set MAU_BROWSER_NETWORK=1');

		await step('Publishing: publish read books; the public profile lists them', async () => {
			await go('/settings/publishing', 'Publish something');
			await click('button', 'Publish something');
			await page.select('select', 'finished');
			await click('button', 'Publish');
			await until('No ratings or notes');
			await go('/u/rri', 'Read');
			await until('A Wizard of Earthsea');
		});

		await step('Publishing notes: a book opened from the gallery shows them', async () => {
			server.sql(
				"UPDATE books SET notes = 'Ged learns the true name.' WHERE work_id = (SELECT id FROM works WHERE title = 'A Wizard of Earthsea')"
			);
			await go('/u/rri', 'A Wizard of Earthsea');
			await Promise.all([page.waitForNavigation(), click('a.bk', 'A Wizard of Earthsea')]);
			await until('Not published');
			if ((await text()).includes('Ged learns the true name.'))
				throw new Error('notes unpublished');
			await go('/settings/publishing', 'Show notes');
			await click('button', 'Show notes');
			await until('Includes notes');
			await go('/u/rri', 'A Wizard of Earthsea');
			if ((await text()).includes('Ged learns the true name.'))
				throw new Error('notes on the profile');
			await Promise.all([page.waitForNavigation(), click('a.bk', 'A Wizard of Earthsea')]);
			await until('Ged learns the true name.');
		});

		await step(
			'Public pages: the mark at the top; no axe violations in light and dark',
			async () => {
				const [item] = server.sql('SELECT token FROM publications');
				const [book] = server.sql(
					"SELECT b.id FROM books b JOIN works w ON w.id = b.work_id WHERE w.title = 'A Wizard of Earthsea'"
				);
				const found = [];
				// Public pages follow only the system's scheme, so dark needs its own browser.
				for (const dark of [false, true]) {
					const pb = dark ? await openBrowser({ dark: true }) : b;
					try {
						for (const [w, h] of [
							[1440, 900],
							[390, 844]
						]) {
							await pb.page.setViewport({ width: w, height: h });
							for (const path of [
								'/u/rri',
								`/s/${item.token}`,
								`/s/${item.token}/${book.id}`,
								'/u/nobody'
							]) {
								await pb.page.goto(server.base + path);
								const first = await pb.page.$eval('main > :first-child', (e) => [
									e.className,
									e.getAttribute('href'),
									e.textContent.trim()
								]);
								if (first.join() !== 'brand,/,mau') throw new Error(`${path}: ${first}`);
								for (const v of await pb.axe())
									found.push(`${dark ? 'dark' : 'light'} ${w}px ${path}: ${v}`);
							}
						}
					} finally {
						if (dark) await pb.browser.close();
					}
				}
				if (found.length) throw new Error(found.join('\n        '));
			}
		);

		await step('Unknown addresses show the Page not found card', async () => {
			await go('/no/such/page', 'Page not found');
			const title = await page.title();
			if (title !== 'Page not found · mau') throw new Error(title);
			await click('a', 'Go to Home');
			await until('Pick up where you left off');
		});

		const pages = [
			['/', 'Home · mau'],
			['/reading', 'Reading · mau'],
			['/catalog', 'Catalog · mau'],
			['/catalog/libraries', 'Libraries · mau'],
			['/add', 'Add a book · mau'],
			['/settings', 'Settings · mau'],
			['/settings/account', 'Account · mau'],
			['/settings/password', 'Password · mau'],
			['/settings/two-factor', 'Two-factor · mau'],
			['/settings/sessions', 'Sessions · mau'],
			['/settings/recovery', 'Recovery codes · mau'],
			['/settings/publishing', 'Publishing · mau'],
			['/settings/google-books', 'Google Books · mau'],
			['/settings/import', 'Import & export · mau'],
			['/settings/admin/users', 'Users · mau'],
			['/settings/admin/signup', 'Signup & invites · mau'],
			['/settings/admin/providers', 'Catalog providers · mau'],
			['/settings/admin/queue', 'Review queue · mau'],
			['/settings/admin/catalog', 'Shared catalog · mau'],
			['/settings/admin/audit', 'Audit log · mau'],
			['/settings/admin/stats', 'Instance stats · mau']
		];
		await step('Every page loads with its tab title and no console errors', async () => {
			const before = b.errors.length;
			for (const [path, title] of pages) {
				// Until the page's own code and styles are in: the title comes
				// from the address first, and leaving mid-load aborts them.
				await page.goto(server.base + path, { waitUntil: 'networkidle0' });
				// Pages set their title once loaded; a busy machine can take a while.
				const end = Date.now() + 5000;
				let seen = await page.title();
				while (seen !== title && Date.now() < end) {
					await sleep(100);
					seen = await page.title();
				}
				if (seen !== title) throw new Error(`${path}: title "${seen}"`);
			}
			if (b.errors.length > before) throw new Error(b.errors.slice(before).join('\n'));
		});

		await step('No axe violations (WCAG 2.1 AA) in light and dark, phone and desktop', async () => {
			const found = [];
			for (const theme of ['light', 'dark']) {
				await page.evaluate((t) => localStorage.setItem('mau.appearance', t), theme);
				for (const [w, h] of [
					[1440, 900],
					[390, 844]
				]) {
					await page.setViewport({ width: w, height: h });
					for (const [path] of pages.slice(0, 8)) {
						// Rendered, not just a fixed wait: a busy machine is slower.
						await page.goto(server.base + path, { waitUntil: 'networkidle0' });
						await page.waitForSelector('main h1');
						for (const v of await b.axe()) found.push(`${theme} ${w}px ${path}: ${v}`);
					}
				}
			}
			await page.evaluate(() => localStorage.removeItem('mau.appearance'));
			if (found.length) throw new Error(found.join('\n        '));
		});

		await step('Signed out: the landing page, and app pages go to sign-in', async () => {
			await page.deleteCookie({ name: 'mau_session', domain: 'localhost' });
			await page.evaluate(() => localStorage.clear());
			await go('/', 'your personal library and reading log');
			await until('Source code licensed under AGPL-3.0');
			const v = await b.axe();
			if (v.length) throw new Error(v.join('\n'));
			await go('/reading', 'Forgot your password?');
			if (new URL(page.url()).pathname !== '/signin') throw new Error(page.url());
		});
	} finally {
		await b.browser.close();
		server.stop();
	}
	return done();
}
