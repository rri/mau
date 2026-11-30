# mau: product and technical specification

mau is a self-hosted personal library and reading tracker. This document
collects every decision made during the design phase (2026-11-01). The
interactive mocks in `mocks/` show the approved behavior; where a mock and this
document disagree, this document wins.

## 1. Product basics

- Responsive web app, installable (PWA), works fully offline.
- Self-hosted. Multi-user: one instance can serve many people.
- Private by default. Each user can publish parts of their library publicly.
- No email anywhere: no addresses collected, no mail sent.

## 2. Accounts and authentication

### Sign-in
- Username and password, with optional two-factor codes from an authenticator
  app (TOTP). No passkeys, and no signing in to mau with another site's
  account. (Passkeys were the first design; see docs/DECISIONS.md, "After
  launch".) mau is itself an OAuth provider for other apps (§2a).
- Sign-in screen: **Username**, **Password**, **Sign in**, a **Forgot your
  password?** link, and **Create an account** only when signup is open.
  Otherwise it says "New here? Ask for an invite link." With two-factor on, a
  second step asks for the app's 6-digit code; a recovery code works instead.
- Sessions: server-side, 30 days rolling, viewable and revocable in Settings.

### Passwords
- At least 10 characters, at most 256. No rules about character types. Refused:
  the most common passwords (a list built into the server) and the username.
  Stored as Argon2id hashes.
- Changing it (Settings → Password) signs out every other device; this one
  stays signed in. Setting a new one through recovery or a reset link signs
  out every device.

### Two-factor
- Optional, per account (Settings → Two-factor). Setup shows a QR code and the
  key as text; it's on once the app's first code is entered.
- Codes: 6 digits, 30 seconds, SHA-1 (what every common app supports); the
  codes just before and after the current one are accepted too; each code
  works once.

### Signup
- Signup mode is set by an admin: open, invite-only (default), or closed.
- Invite links: single-use, expire after 7 days, revocable. Who can invite is
  set by an admin (default: admins only; optionally every user, with a
  per-user limit on pending invites).
- Flow: choose username (availability checked live) and display name → create
  a password (typed twice) → recovery codes
  shown once; "Start using mau" stays disabled until "I've saved these codes"
  is ticked → Home ("Welcome, *name*!") with **Add your first book** and
  **Import from Goodreads, StoryGraph…**. No tour.
- Expired or used invite: explains why and says to ask the inviter for a new link.
- First admin: on first start the server prints a one-time setup link to its
  log. The account created through it becomes admin. The link expires on first
  use; a new one is printed on each restart until an admin exists.

### Usernames
- 3–30 characters: a–z, 0–9, `_`, `-`. Case-insensitive. Reserved words blocked.
- Changeable. The old name stays reserved for that user for 30 days. The old
  profile address stops working immediately; links to published items keep working.

### Recovery
- 10 single-use recovery codes, shown once at signup. Regenerating voids the
  old set and shows the new set once. Settings shows how many are left.
- **Forgot your password?** asks for username, a recovery code, and a new
  password, then signs in. Two-factor stays as it was.
- A recovery code also works in place of an authenticator code.
- Last resort: a one-time reset link (works once, 24 h) from an admin
  (Settings → Admin → Users) or the server command `mau reset-password
  <username>`. It sets a new password and turns two-factor off. It's recorded
  in the audit log and shown to the user under Recovery activity.

### Confirmation required for
Changing the password or username, turning two-factor on or off, regenerating
recovery codes, and deleting the account; for admins, also issuing a reset
link, deleting a user, and making someone an admin (each can take over or
remove accounts). The password, plus an authenticator (or recovery) code when
two-factor is on. Valid for 10 minutes. Cancelling changes nothing and says so.

## 2a. Apps and API access

Other programs can read and change a reader's library through the API at
`/api/v1` (reference: `docs/API.md`), with a bearer token. Tokens come two
ways; underneath they're the same kind of access:

- **Personal access tokens**, generated in Settings › Access Tokens for the
  reader's own scripts: a name, what it may do (scopes, under READ and READ &
  MODIFY), and an expiry of 30, 90 (default) or 365 days, or never.
  Generating one needs a password confirmation. The token (`mau_pat_…`) is
  shown once, with **Copy token**; **Done** waits for "I've saved it". The
  list shows each token's name, its first characters, what it allows (the
  same two groups, as small chips), its expiry and when it was last used,
  with **Revoke**.
- **Connected apps** ("Sign in with mau", OAuth 2.1 with PKCE). An app is
  known by its address (its `client_id`, an `https://` address, or
  `http://localhost…` while it's being built); nothing is registered or
  approved in advance. An app may only send people back to its own address,
  unless a small JSON document at its address lists loopback or app-scheme
  addresses (native apps). An app in a browser (a static site) gets its token
  from its own page's JavaScript.
- **The flow:** the app sends the browser to `/oauth/authorize`. A bad app
  address or return address gets mau's own error page, never a redirect.
  Signed out, the reader signs in first (or signs up, where signup is open)
  and comes back. Then **Connect an app**: "*host* wants to use your mau account", the account ("Signed in as
  *name* @*username*"), **Continue as *name*** and **Use another account**
  (signs out, then back after signing in). Then **Allow *host*?**: everything
  the app asked for, as short labels under READ and READ & MODIFY (notes
  highlighted, with "Your notes are private…"); a note when the app runs on
  this computer; "Once you allow access, you'll be redirected to *host*".
  **Allow** (with a password confirmation) or **Deny**: all or nothing. Both
  go back to the app. Requests last 10 minutes; answering an expired one
  shows "This request has expired".
- **Tokens for apps:** an access token for an hour and a refresh token for 30
  days, replaced on every use; using an old one ends the app's access.
  Settings › Access Tokens lists connected apps by address, with what each
  may do and **Disconnect**.
- **Scopes** (labels in brackets): `profile:read` (Profile); `books:read`
  (Books and tags), `books:write` (Books), `books:delete` (Removing books);
  `tags:write` (Tags); `reading:*` (Reading progress); `ratings:*` (Ratings);
  `notes:*` (Private notes); `copies:*` (Copies and locations);
  `catalog:search` (Catalog search); `publishing:*` (Publishing). READ holds the
  `:read` scopes and catalog search; READ & MODIFY the rest. In full:
  `profile:read`; `books:read`, `books:write`, `books:delete`;
  `tags:write`; `reading:read`, `reading:write`; `ratings:read`/`:write`;
  `notes:read`/`:write`; `copies:read`/`:write`; `catalog:search`;
  `publishing:read`/`:write`. Changing something includes seeing it. Nothing about
  the account itself (password, two-factor, sessions, recovery codes, tokens,
  connected apps, the Google Books key), imports, invites, or admin can be
  reached with any token, an admin's included.
- **When tokens end:** revoking or disconnecting; expiry; a password set
  through a recovery code, a reset link or `mau reset-password` (every token
  and connection). A password changed in Settings keeps them (they're listed
  and revoked separately). A suspended account's tokens stop working until
  it's unsuspended; deleting the account deletes them.
- **Admins** see every connected app by address (Settings › Admin › Apps),
  with how many people connected it (never who), and can **Block** an
  address: everyone's connections to it end, and nobody can connect an app
  there until it's unblocked.

## 3. Data model

- **Work → Edition → Copy.** A shared catalog of works and editions, with
  per-user overrides (title, authors, cover) that only that user sees.
- **People on a work:** all authors are equals (no co-author). Translator,
  editor, and illustrator are separate non-author roles. Lists and covers show
  authors only; the detail page shows the others. Author sort uses the
  first-listed author's surname.
- **Catalog and libraries.** A **library** holds books and has one or
  more owners, all equals. A reader's **Catalog** shows each of their books
  once (the server keeps one item per book, whatever devices send), and
  every book is in at least one of the libraries they own, maybe several
  (shared with different people). Which libraries a book is in can change
  at any time. Nobody deletes a library: owners can only leave it, and a
  library nobody owns is removed behind the scenes. The Catalog has exactly one
  **default library**, where new books go (added, imported or through the
  API). Every reader starts with one, "Personal Library", so far the only
  one: the Catalog shows its books exactly as before.
- **What belongs to whom.** A library holds the book and its **copies**
  (a copy is in one library; the household's copies stay with the
  household's library). The reader's **Catalog item** is theirs alone:
  manual order position, active flag, edited details, tags, rating (1–5
  whole stars, per book), notes (per book), readings and progress. A
  co-owner has their own item for each book in a shared library.
  Removing a book takes it out of every library of the reader's; taken
  out of one library it stays in the others, and out of its last it
  leaves the Catalog.
- **Manual entries** belong to the library they were entered into: its
  owners, and the owners of any other library holding the book, can see
  them; nobody else until an admin adds them to the shared catalog. If
  that library goes while another still holds the book, the entry passes
  to it.
- **Copy:** format (hardcover, paperback, ebook, audiobook), location (free
  text), optional edition. Format and edition are chosen separately. A book is
  "owned" when it has at least one copy.
- **Reading:** start date, finish date, total pages, current page, and a log of
  progress events stored with the user's local date. Re-reading creates a new
  reading.
- **Tags:** free-form, case-sensitive, matched verbatim. Autocomplete
  (case-insensitive substring, starts-with first) is the only guard against
  near-duplicates.
- **ISBNs:** ISBN-10 and ISBN-13 accepted, check digit validated, stored as
  ISBN-13.
- **Time zone:** per user, detected from the browser at signup, editable in
  Account. "Today" and calendar days use it.
- **States:** a book is *active*, *inactive* (includes never started and
  paused), or *finished*. There's no "did not finish"; abandoned books just stay
  inactive.

## 3a. Landing page

- Visitors who aren't signed in see a landing page at `/`; every other page
  still sends them to sign in. Signed in, `/` is the home page (§3b).
- One centered column in the logo's navy (the same look in light and dark
  mode): the large logo, "mau" in Pinyon Script, the tagline "your personal
  library and reading log" in small caps, a random quote, and **Sign in**
  (plus **Create account** when signup is open). Nothing on the sides.
- The quote is one of 1,028 hand-picked lines of public-domain science
  fiction (authors and translators who died by 1955), a new one on each load,
  shown with author, title (linked to its free Project Gutenberg page) and
  year where known. Source and selection: `crates/mau-server/data/README.md`.
- Footer: the site footer (§10), in the landing page's colours.
- The logo on the sign-in and other public pages links back to it.

## 3b. Home (signed in)

- `/` for signed-in readers; the Reading view moved to `/reading`. Signing in
  or signing up lands here. On wide screens the sidebar logo is the link (it
  gets an accent ring while you're home); phones get a fourth tab, **Home**,
  before Reading.
- Header: today's date, then "Good morning/afternoon/evening, *name*!"
  ("Welcome, *name*!" while the library is empty, with Add and Import), with
  room between the two and below.
- **Pick up where you left off**: up to five active books with progress, the
  reading buttons (READ-16), and "about N days left at your pace" (from the last 28 days of
  that book; hidden without recent reading). "All N books" opens Reading.
- **Your reading trends** (same heading style), with two subheadings:
  **Last 14 days** (pages per day as bars) and **2026 (so far)** (books
  finished, pages read, days with reading; unknown finish dates don't count),
  three tiles side by side at every width.
- No streaks, no "nothing yet today", no per-day average, no monthly chart.
- All figures come from the synced library, so the page works offline.

## 4. Reading view (progress view)

- One continuous list of all unfinished books: active books first, then
  inactive. No section headers. Finished books are hidden.
- **Ordering:** the whole list is one manual order (a drag handle on every
  row). Nothing reorders on its own: moving progress, page edits, and edits on inactive
  books never move a row.
  - Play moves a book to the end of the active books. Pause moves it to the top
    of the inactive books. A newly added book goes to the top of the inactive
    books.
  - Dropping an inactive book between active books activates it there.
    Dragging an active book down keeps it active and moves it to the end of the
    active books. Dropping at the edge between the groups changes no one's state.
  - Keyboard: the up and down arrow keys on a drag handle move that book one
    place within its group (play and pause move books between the groups).
    Each move shows the usual undo toast, and focus stays on the handle.
- **Progress is in pages,** with a total entered by the user ("page 140 of
  304"), **or in percent** ("42%") for a copy whose page count isn't known
  or wanted. A percent reading can keep the copy's page count without using
  it, and either kind can switch to the other in the progress editor (to
  pages once a page count is entered); the position converts and the switch
  logs no reading. Percent readings count toward days read and pace, never
  toward pages read.
- **Progress slider:** a book's progress is a slim bar with a round thumb
  (on Home, Reading rows and the book page, for any started, unfinished
  book; grey on inactive books). Dragging it moves the thumb and the "page X
  of Y" text along live; letting go saves the new position (pages counted
  read today, as any progress change) with an undo toast for 10 seconds. On
  touch it moves only on a sideways drag, so scrolling past it or a stray
  tap changes nothing; with a mouse a click on the bar jumps there. Arrow
  keys step one page (1% in percent), Page Up/Down ten, Home/End to the
  ends; the change saves once the keys pause or focus leaves. Dragging to
  the end finishes the book (below). It sits between the author line and
  the progress text with room for the thumb on either side, so it never
  touches them. Never-started books show a dashed line in its place.
- Tapping the progress opens inline fields: current page and total pages
  (or percent and the copy's page count), with Save and Cancel; the row's
  buttons hide meanwhile.
  Moving back is a rewind within the same reading.
- First activation of an unstarted book (via play, or dragging it between
  active books) opens inline setup asking for total pages, with a tappable
  "Catalog lists N pages" hint and the field starting empty, or **Don't
  know? Track by percent**. It starts at page 0 (or 0%) and logs nothing.
- Lowering the total to or below the current page caps the page and finishes
  the book (with undo).
- Reaching the total finishes the book automatically (undo toast) and the row
  leaves the list.
- Rows show cover thumbnail, title, author, the progress slider, "page X of Y",
  and "+N pages today" or "last read …". Active rows have a teal edge and a pause
  button. Inactive rows are dimmed and have a play button.
- **Reading buttons**, the same wherever a book has them (Home, Reading list
  rows, the book page): round, all one size, right-aligned so they line
  up from row to row. Active: finish (check mark),
  pause. Inactive: finish, start (play; resume if started). Finished books
  have **Re-read** on their book page. The cover or title opens the book.
  Finish sets today's date at once, with an undo toast, and leaves the
  position where it was (nothing counts as read today). A never-started book
  gets a reading finished today (in pages when the catalog knows the count,
  else percent). A finished book can't be set back to Inactive.
- **Search** (always visible under the header): title or author, among the
  unfinished books only, with "N of M books" and **Clear search** while typed.
  It starts empty on each visit. Drag handles hide while searching; the reading
  buttons and page edits still work on the results.
- **A list only.** Covers in a grid are the Catalog's (with the Active and
  Inactive chips for the same books).

## 5. Catalog view

- Every book in the reader's libraries, including finished ones, each once.
- Three rows above the books, by what they're for: the header (the title,
  the library icon (a columned building) "Libraries", **+**); the search with **Filters**; and the
  count with Sort and the list/grid switch.
- Layout: list or grid (cover artwork with title below), switchable.
- **Filters** (a button beside the search, with how many are in use) opens a
  panel: **Reading state** chips **Currently Reading / Shelved / Read** (several
  can be selected, all on by default); with two or more libraries, a
  **Libraries** dropdown ("All libraries", one name, or "N libraries",
  opening checkboxes; a shared library with its people icon and "with …"; a
  book shows if any of its libraries is ticked); **Owned only**; and **Tags**
  (several must all match). The panel starts shut; closing it keeps the
  filters. Filters in use show under the search as chips, each with × to
  remove it ("Currently Reading", "Shelved", a library's name, "Owned", "#classics"),
  and **Clear filters**. Text search covers title and author. Turning off
  every state chip is allowed and shows an empty list with a hint.
- Sort: recently added (default), title (ignores leading The/A/An), author
  (first author's surname), recently read (unfinished books after, newest
  added first).
- Layout and sort are remembered; filters reset on each visit. A count line
  ("16 books" / "3 of 16 books").
- Long lists draw 60 books at a time and the next 60 as you near the end
  (also a **Show N more** button). Search, filters, sort, and the count
  cover the whole library; a new search, filter, or sort starts from the top.
  Coming back from a book keeps the books drawn and the scroll position. The
  Reading view does the same.
- List rows: cover, title, author, state ("Currently Reading · page X of
  Y"; "Shelved" with pages if any progress; "Read · date" with only the
  latest date, or just "Read" when it isn't known), up to two tags, the libraries it's in (always, even
  with one), and a shelf icon if owned.
- **Choosing books** (as in a mail app): a checkbox on every book (in the
  grid, on the cover's corner) and one at the head of the list for all of
  them (a dash when some are chosen); with any chosen, the count reads "N
  chosen" and the **File in…** picker beside it opens the reader's
  libraries, each ticked when all the chosen books are in it, a dash when
  some are, empty when none are. Ticking puts those not in it in;
  unticking takes them all out (asking first, "Remove books from your
  catalog?", naming those that would leave the catalog, with **Skip these**
  to leave them be). The
  choice stays after each change; the changed rows are highlighted for a
  moment and a toast says what happened. A new search or filter clears it.
- Grid tiles: cover with badges (an active dot or a "Read" label top-left, owned
  top-right), progress bar if started and unfinished (its space is always
  kept so titles line up), title below.
- **+** in the header opens Add a book; the library icon ("Libraries")
  opens the libraries (§5a).

## 5a. Libraries

- Books are always added to libraries and taken out of libraries, never to
  or from the catalog as such: a book taken out of its last library leaves
  the catalog. Nobody deletes a library; owners leave it, and one nobody
  owns goes by itself.
- **Catalog › Libraries** (`/catalog/libraries`): each library: its name (a shared one with a people icon and "with *names*"),
  **Default** on the default, and "N books"; each opens its page. **New
  library**: a name (up to 60 characters, unique among yours ignoring case;
  up to 20 libraries), **Create library**, which opens it.
- **A library's page** (`/catalog/libraries/<id>`, trail Catalog ›
  Libraries › *name*): "N books" and **Default** ("New books are added to
  this library by default."), or **Make default**; **Name** with **Rename** ("Renaming
  it renames it for everyone who owns it." when shared); **Owners**;
  **Invites**; **Leave library**.
- **Invites** (any owner; owners are equal: any of them renames, invites,
  revokes): "Each link lets one person join as an owner, within 7 days."
  **Who is it for?** (a note, up to 80 characters, unique among the
  library's links still out) and **Create invite link**, which copies the
  link (`/join/<token>`, 128 bits) and lists it. Each link, newest first:
  its note; while out, **Pending**, "Expires in N days · by *owner*", the
  link itself (always shown, to copy again), **Copy link** and **Revoke**;
  afterwards "Accepted by *name* · date", "Declined by *name* · date",
  "Revoked · date" or "Expired · date", until 30 days after it ended, when
  it's deleted (its link is then unknown). Up to 100 links out per library.
  An owner leaving revokes the links they made that are still out.
- **Joining** (`/join/<token>`, like "Sign in with mau"): signed out, sign
  in first ("Sign in to answer your invite to a library.") and come back.
  Then "*owner* invites you to co-own *library*.", the account ("Signed in
  as"), **Continue as *name*** or **Use another account**; then "Co-own
  *library*?" with its book count and owners, "Its books join your catalog.
  Your readings, ratings, notes and tags stay private.", **Decline** and
  **Accept**. Accepting makes the reader an owner: the library's books join
  their catalog (one book each: one they had gains the library; new ones
  go to the top of Shelved), with its copies and manual entries, at their
  next sync; toast "You now co-own *library*" and the library's page.
  Declining ends the link ("Invite declined"). A used, declined, revoked or
  expired link says so ("This invite has expired", "…has already been
  used", "…was declined", "…was revoked"; "Ask *owner* for a new one.");
  someone who already owns it is offered **Open *library***; an unknown
  link: "This invite link doesn't work. Ask for a new one."
- **What co-owners share**: the library's books, copies and manual entries.
  Each keeps their own readings, rating, notes, tags and reading order,
  which no other owner sees. A book one owner takes out of a shared library
  leaves the others' catalogs only if they have nothing of their own on it
  (no readings, rating, notes or tags, and not reading it); otherwise it
  goes into their default library (or another of theirs).
- **Leaving**: never the default library ("You cannot leave your default
  library. Make another library your default first.", or with no other
  library, "…Create another library and make it your default first."), so a
  reader always has one. Otherwise, alone in it: "You are the sole owner of
  this library, so it will be deleted when you leave. This action cannot be
  undone." The dialog: "To avoid losing data, you may copy all your books to
  another library before you leave. Would you like to do that?", **Copy all
  my books** with a dropdown of your other libraries (the default first), or
  **Don't copy any books** ("N books will be lost from your catalog" or "No
  book will be lost from your catalog"). Copying a library others still own
  leaves its owned copies with them; from your own library they come too
  (joining any in the other library). A book already in the other library
  stays one book. The others keep the library; with nobody left, it goes.
  Toast "Left *name*[: N books copied to *other*][, M gone from your
  catalog]".
- **The default library** is chosen on a library's page or in Settings ›
  Account ("New books go to"), the same on every device, after a
  confirmation for any library: "Make *name* your default library?", "New
  books you add go into this library by default. Books may also be copied
  here without your action, for instance, a book you've read or noted, if a
  co-owner removes it from another library you share.", **Cancel** (in
  Settings the choice goes back) or **Make default**. Creating an invite
  link for the default library asks too: "Share your default library?",
  "This is your default library. Books may be copied here without your
  action and shared with its co-owners, for instance, a book you've read or
  noted, if a co-owner removes it from another library you share.",
  **Cancel** or **Create invite link**.
- Making, renaming, the default and leaving need a connection ("Libraries
  need a connection."); putting books in and taking them out work offline.

## 6. Book detail page

- Header: cover, title, author, first publication year. A ⋯ menu with **Edit
  details** (title, author, cover upload; a personal override with "Reset to
  catalog"). Under the header, **File in…** shows and changes
  which libraries hold it (out of its last one, after a confirmation that
  lists what will be
  deleted; permanent).
- Sections in order: status, rating and notes, tags, copies, reading activity.
- Status: the same reading buttons and page edit as the Reading view; a
  finished book has **Re-read**.
  Activating a finished book starts a re-read at page 0 with the same total
  and returns it to the Reading view.
- Notes save automatically. No catalog description is shown.
- Copies: format, location, and edition line (publisher, binding, year).
  "Add copy" lists editions from the catalog plus any added by ISBN or by hand.
- Manual entries show **Suggest for shared catalog**.
- Reading activity: one calendar for the whole book across all readings, one
  row per year with reading (empty years skipped), shaded 1–9 / 10–24 / 25–49 /
  50+ pages a day, legend "Less … More", tooltips per day. Below it, daily
  summaries grouped per reading, latest expanded, with rewinds as their own lines.
  Only what was logged shows: no "0 days read" or "0 pages", and no
  calendar (or legend) without reading days. Each reading's heading says
  what's known of its dates (see BOOK-17). A finished reading without its
  finish date takes one inline (BOOK-18); any reading can be deleted
  (BOOK-19).

## 7. Adding books

- One search box for title, author, or ISBN (detected automatically). Search
  runs when you press Enter. A **Scan** button opens a live camera scanner
  (zxing-wasm, loaded on demand); typing the ISBN is the fallback.
- Results are works with year and edition count. Books already in your
  catalog are marked **In your catalog**; picking one offers "add another
  copy".
- Picking a result opens a confirm sheet: edition (defaults to the scanned or
  typed ISBN's edition, otherwise "Not sure / choose later"), **I own a copy**
  (off by default; reveals format and location), and tags. Add puts the book at
  the top of the inactive books. You stay on the add screen with a toast and a
  "View" link. The scanner doesn't reopen automatically. No "Start reading now".
- Manual entry: title and author required; more people with roles, first
  published year, cover upload, and edition details optional. Before saving,
  similar catalog titles are offered ("Is it one of these?"). Manual entries
  are private to their creator unless suggested for the shared catalog.
- Metadata providers are configured by an admin: Open Library built in;
  Google Books, Hardcover, and ISBNdb with the admin's own keys. They're tried
  in the admin's order, moving to the next only when results are missing or thin.
- A user with their own Google Books key (Settings → Google Books) searches
  only Google Books, by title or ISBN.
- Covers come with the chosen result. For a Google Books result, Open
  Library's large cover for one of its ISBNs is tried first, since Google's
  are about 128 px wide.

## 8. Settings

A list of sections, each its own page, then **Sign out**.

- **Account:** display name, short bio (for the public profile), username,
  time zone, appearance (System / Light / Dark, remembered per device), and
  **Delete account** (offers export first, type the username, confirm with the
  password; immediate).
- **Password**, **Two-factor**, **Sessions** (device and browser, last active; no IP or
  location; sign out one or all others), **Recovery codes** (count, meter,
  regenerate, recovery activity).
- **Google Books:** the user's own API key. Saving runs one test search and
  refuses a key Google rejects; afterward only "Key ending in …1a2b" shows,
  with Replace and Remove. Never sent back to the browser; not in exports.
- **Publishing:** Currently Reading, Shelved (unfinished books not being
  read), Read, the whole catalog, one of the reader's libraries, or a tag,
  each at most once (leaving a library unpublishes it). Each is Private (default) or Public. Ratings
  and notes optional per item; they show only on each book's own page,
  never in a gallery (§9). "Make a new link" breaks the old one. Sharing a library
  with specific people is planned as co-owned libraries.
- **Access Tokens:** connected apps and personal access tokens (§2a).
- **Import & export:** import from Goodreads (CSV), StoryGraph (CSV),
  LibraryThing (TSV/JSON), dinky.dev (JSON), or any CSV with column mapping
  (needs Title + Authors, or ISBN). Review before commit: matched / check match
  / not found (add as manual entry or skip) / already in catalog (skipped, nothing
  merged). Unfinished books come in inactive; read books without a date are
  finished with an unknown date; shelves become tags verbatim. Export: full
  JSON (re-importable, also into another mau instance) or simple CSV.
- **Importing a mau export:** a book that came from a catalog provider is
  matched to that work if it's already in the shared catalog, otherwise
  added from that same record as the provider describes it now (Open
  Library; Google with the importer's own key); a private manual entry stays
  one; anything the provider doesn't confirm, and books from older exports,
  are matched like any other file.
- **Import matching:** searches Google Books with the user's own key,
  otherwise Open Library (never the server's Google key). By ISBN when the
  file has one; then title + first author; without a clear match (same title
  ignoring subtitle, notes, a leading article, case and punctuation, and the
  first author's surname among the result's authors), the short title with
  punctuation removed + the surname. If Google refuses a search (quota, bad
  key), Open Library answers for that book and review says how many and why.
  Check-match rows offer what both searches found.
- **Review corrections:** Edit on any row not already on the list: title and
  authors, then Search runs the same search again (not by ISBN). The corrected
  title and authors are used for a manual entry. A corrected row stays in view
  until the tab changes.
- **Saving runs in the background** with "Importing… n of m". Leaving the page
  doesn't stop it; the page picks up the user's latest import (matching,
  review, saving, or the result) when opened again. Done drops it.
- **dinky.dev:** library items ("Title | Author; Author") that aren't deleted.
  Archived items (dinky's done list) are finished with an unknown date, the
  rest inactive in dinky's order (newest first). dinky's created time becomes
  the added date. The first search leaves out trailing (…) notes such as
  "(Dune Series, #2)"; manual entries keep the title as written. No tags.
- **Admin** (admins only): users (make or remove admin, suspend, recovery link,
  delete; the last admin is protected), signup and invites, catalog providers
  (order, keys, on/off), review queue (edit, merge into existing, add to shared
  catalog, decline), shared catalog editor (users' overrides still win for
  them), apps (connected apps by address; block), audit log (kept forever),
  instance stats.

## 9. Public profile

- Every public page (profile, an item's page, a book's page, "Nothing
  here") starts with mau's mark at the top left: the 34px icon (the
  favicon's Bengal, legible at that size) and "mau" in Pinyon Script,
  linking to the instance's front page. Nothing else is branded.
- **One gallery everywhere.** Every published item, on the profile and on
  its own page, is cover rows (five across; three on phones), whatever it
  holds and whether or not it publishes ratings or notes. Each tile: the
  cover, a progress strip under it while the book is being read (its space
  always kept, so titles line up), the title, the authors, and where the
  book stands: "Currently Reading · page X of Y" (or "Currently Reading ·
  42%"), "Shelved", "Read · Oct 2026" (or "Read" without a known date).
  Pages only while reading. Ratings and notes never show in a gallery.
  Each tile opens the book's page.
- `/u/username`: display name, @username, bio, then a section per published
  item, headed with its name and "See all N" (always, linking to the
  item's page). Previews are two full rows: up to 10, or 9 on phones when
  there are more. Currently Reading follows the reader's own order. The
  site footer (§10) closes the page.
- Each published item also has its own link (`/s/token`), titled with the
  item's name ("Currently Reading", "Shelved", "Read", "Catalog", a
  library's name, "#tag") and the
  owner, with no second heading above the list. A suspended owner's pages
  show "Nothing here". Shelf titles line up at the top of each row.
- **A book's page** (`/s/token/book`, only for the item's own books;
  anything else is "Nothing here"): the trail *owner* › *item* › *title*
  (under 600px only "‹ *item*"), the cover, title and authors, then the
  same three sections every time: **Status** (as on its tile), **Rating**
  (five stars, the chosen ones filled; "Not rated"; or "Not published" when
  the item leaves ratings out) and **Notes** (in full, line breaks kept;
  "No notes"; or "Not published"). Nothing disappears for being empty.
- Nothing published: the profile shows the same "not found" page as an
  unknown name, so names and bios can't be looked up.
- Search engines may index profiles and published pages.

## 10. Visual design

- "Clean and crisp": cool neutral greys, white surfaces (near-black in dark
  mode), Instrument Sans throughout (self-hosted; headings semibold), vivid emerald accent
  (#047857 light, #34d399 dark). Every text pair is at least 4.5:1.
- Follows the system light or dark mode, with an override in Settings.
- Comfortable density: 64px rows, 40px round reading buttons, 20px side padding.
- Active books sit on a softly tinted card with an accent bar on the left;
  inactive books have desaturated covers and grey titles.
- Logo: two Bengal cats reading an open book on a navy badge, no lettering
  (web/static/logo.svg). It's the branding: a badge as wide as the tab
  buttons (176px) at the top of the wide-screen sidebar, the landing page's
  badge, and a 112px badge on the sign-in, sign-up, invite, reset, setup and
  error pages. Installed-app splash screens are navy (#1E242B) to match.
- Icon: the logo's brown Bengal alone, larger, over the book's edge, with a
  thin amber edge on the badge so it shows on dark tab bars
  (web/static/icon.svg), because the full logo blurs at small sizes. It's
  every icon: the browser tab, favicon.ico (16, 32, 48px), the installed
  app's icons (192 and 512px), the 34px mark beside "mau" at the top of the
  public pages (§9), and, on a full navy square without the badge edge, the
  maskable icon and the iPhone home-screen icon.
- Phones: a tab bar Home · Reading · Catalog · Settings floating above the
  bottom edge (at least 14px, more where the phone needs room for its home
  indicator), rounded, with tabs 62px tall; the current tab is tinted. It
  stays clear of the browser's own bottom bar. On wide screens it becomes a
  sidebar docked to the left of a 720px content panel; the content stays
  centered on screen (from 1120px wide; narrower, the pair is centered).
- Covers: real covers everywhere. Without one, a generated image that looks
  like a book cover with the title and author, lettered in Instrument Sans.
- Public pages use the same font and colors.
- **Site footer**, the same on every page (the app's sections and pages,
  landing, sign-in and the other public pages, the error page, public
  profiles and published items): a link to github.com/rri/mau · "Source code licensed
  under AGPL-3.0", centered in small muted text, at the foot of the page
  however short it is (above the phone tab bar's space).
- Section titles (Reading, Catalog, Settings) sit at exactly the same height:
  their title row is always as tall as a row of 38px header buttons, whether
  it has buttons or not.
- Breadcrumbs above page titles: earlier steps are accent links with a soft
  hover, chevrons between, the current page plain and bold; on phones only
  "‹ parent". A book and Add a book start from the section you came from
  (Home, Reading or Catalog; Catalog when opened directly), and that section's
  tab stays highlighted. Settings pages: Settings › page; admin pages:
  Settings › Admin › page.
- Reference: mocks/style2.html (Geist, Emerald, Tinted cards, Docked sidebar).

## 11. Offline and sync

- Every screen works offline. Each device keeps a copy of the user's data.
  A new device downloads its library in the background, 200 books at a time
  (active books first), and is usable from the first page; a line at the top
  shows "Downloading your library · N of M books". Until the first page it
  shows "Loading your library…", never an empty library; after that its copy
  shows at once. The download carries only live rows (nothing deleted),
  resumes after a reload, and changes made meanwhile sync when it's done.
- Changes are recorded as an operation log (ID, device timestamp with a hybrid
  logical clock) and synced; the server applies them in timestamp order with
  per-action rules.
- Conflicts: the latest change by device time wins, quietly. This includes
  progress: concurrent offline taps on two devices don't add up; the later
  position wins, and the overridden taps don't count in the calendar or
  "today" totals.
- Features that need the server (catalog search, ISBN lookup, import, admin,
  publishing) show "Needs a connection" offline. Manual entry works
  offline; the similar-title check runs on sync.

## 12. Technical stack

- **Server:** Rust, Axum. **Database:** SQLite via sqlx (compile-time checked
  queries, built-in migrations). **Passwords:** argon2; two-factor codes
  with hmac and sha1.
- **Frontend:** SvelteKit with the static adapter (single-page app), embedded
  in the server binary. No Node at runtime.
- **API:** JSON REST under `/api`, frontend types generated from Rust, for the
  signed-in browser (session cookie, same origin). The public API is
  `/api/v1` with bearer tokens only, open to any origin (CORS `*`, no
  credentials); OAuth at `/oauth/authorize`, `/oauth/token`, `/oauth/revoke`
  and `/.well-known/oauth-authorization-server`.
- **Sessions:** random ID in an HttpOnly, Secure, SameSite=Lax cookie; stored
  in SQLite.
- **Covers:** files in the data directory named by content hash, resized to a
  few sizes. Provider covers are downloaded and cached; pages never load
  third-party images.
- **Config:** TOML file (e.g. `/etc/mau/mau.toml`: listen address, public URL,
  data directory, trusted proxies) with `MAU_*` environment overrides. Runtime
  settings live in the database and are changed in the admin UI.
- **HTTPS:** behind the user's reverse proxy. mau listens on plain HTTP and
  trusts forwarded headers only from configured proxy addresses.
- **Deployment:** a single binary. No Docker image. Releases are a static
  x86-64 binary (musl, with mimalloc). The public instance is
  https://maubooks.org: every push to `main` that passes CI deploys there
  (`deploy/README.md`).
- **Backups:** daily consistent SQLite snapshot into the data directory,
  keeping the last 7 (configurable), plus a `mau backup <path>` command.
- **Repository:** one repo with a Cargo workspace (`crates/`) and `web/`; one
  build command produces the binary. Public at https://github.com/rri/mau;
  GitHub Actions runs every test layer except the Firefox suite.
- **Tests:** see §15.
- **License:** AGPL-3.0.

## 13. Assumptions to confirm

These came up while writing this document and haven't been decided explicitly:

1. **Offline copy contents:** each device stores the user's whole library,
   including cover thumbnails (not full-size covers).
2. **Signing out** of a device deletes its offline copy, including unsynced
   changes; mau warns first if any are unsynced.
3. **Revoked sessions:** a device keeps working offline until it next
   connects, then is signed out; its unsynced changes are discarded.
4. **Operations on deleted things** (e.g. a page step on a book another device removed)
   are dropped silently during sync.
5. **Rate limits** on sign-in (per address and per account), two-factor codes,
   password confirmation, recovery-code attempts, invite redemption, and
   catalog search, to slow down guessing and protect provider quotas.
6. **Provider responses** are cached on the server for 30 days.
7. **Placement:** time zone and appearance settings go in Account (neither
   was in the Settings mock).
8. **Postponed:** lending. Sharing with specific people becomes co-owned
   libraries (planned).

## 14. Behavior by page

Every visible element and what it does, with a behavior ID and the automated
tests that check it. Test codes (details in §15): **C** page or component test,
**U** unit test, **A** API test, **B** Firefox suite, **E** Playwright
end-to-end. Test names start with the behavior ID, so `grep -r HOME-04` finds
them. "—" marks a behavior with no automated test; §15 lists why.

### 14.1 App shell (all signed-in pages)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| SHELL-01 | `/` signed out | Shows the landing page (§14.3), no app chrome. | C |
| SHELL-02 | Any other app page signed out | Replaces the address with `/signin`. | C, B |
| SHELL-03 | Navigation | Wide screens: a sidebar with the 176px logo (link "mau home" to `/`), then Reading, Catalog, Settings, each with an icon. Phones: a floating tab bar Home · Reading · Catalog · Settings above the bottom edge and the home indicator (Home is phones only). The current section has `aria-current="page"`. | C |
| SHELL-04 | Tab on a book or Add a book | The tab of the section the reader came from stays highlighted (Home, Reading or Catalog; Catalog when opened directly). | C |
| SHELL-05 | Settings tab | Highlighted on every `/settings/…` page. On `/` the logo has an accent ring. | C |
| SHELL-06 | Origin | Visiting Home, Reading or Catalog makes it the origin for later books and Add (kept per browser tab, across reloads). | C |
| SHELL-10 | Tab title | Every page sets "*Page* · mau": Home, Reading, Catalog, Libraries, a library's name, Add a book, the book's title, each settings page's heading, Sign in, Invitation, New password, Set up mau, Connect an app. The landing page: "mau · your personal library and reading log". | U, C, B |
| SHELL-11 | Unknown address | A card like sign-in: logo, "Page not found", an explanation, and **Go to Home** (signed in) or **Go to the front page**. Tab title "Page not found · mau". | C, B |
| SHELL-12 | Other routing errors | The same card titled "Something went wrong" with the error's message. | C |
| SHELL-20 | Toast | One at a time, bottom of the screen, `role="status"`, 10 seconds with a shrinking timer bar; an optional action (Undo, View) runs once and closes it. A new toast replaces the old one. | C (UI-01), B |
| SHELL-21 | Dialogs | Every dialog and sheet: focus moves in (to its first field or button), Tab and Shift+Tab stay inside, Escape cancels (only the topmost dialog), and focus returns to what opened it. | C (UI-11, BOOK-33, ADD-13), B |
| SHELL-22 | Breadcrumbs | Above each page title except the main sections: earlier steps are links (or buttons for in-page steps), chevrons between, the last step plain with `aria-current="page"`. Under 600px only "‹ parent". | C, B |

### 14.2 Home (`/`, signed in)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| HOME-01 | Header | Eyebrow: today's date in the reader's time zone ("Wednesday 11 November"). Heading: "Good night" (before 5), "Good morning" (before 12), "Good afternoon" (before 18), "Good evening", then ", *display name*!", by the device's clock. | C |
| HOME-02 | Loading | "Loading your library…" until the device copy is open, and on a device that has never synced until the first sync answers (SYNC-07). | C |
| HOME-03 | Empty library | Heading "Welcome, *name*!", the text "Your books and reading trends will appear here once you add a book.", **Add your first book** (`/add`) and **Import from Goodreads, StoryGraph…** (`/settings/import`). No sections. | C |
| HOME-04 | Pick up where you left off | Section heading, and "All N books" (N = unfinished books) linking to `/reading`. Each active book in Reading order: cover and title linking to the book, the progress slider, "page X of Y · about N days left at your pace". | C, B |
| HOME-05 | Pace | Days left = pages left ÷ (pages read in this reading in the last 28 days ÷ 28), rounded up, at least 1. Hidden when nothing was read in those 28 days. | U, C |
| HOME-06 | Limit | At most five books. | C |
| HOME-07 | Nothing active | "Nothing in progress right now. Choose a book." (link to Reading). | C |
| HOME-08 | Progress slider | As READ-03: moving a book's slider saves its new position, with an undo toast "Moved to page *N*". | C |
| HOME-09 | Links | Cover (hidden from screen readers, not a tab stop) and title open the book. | C |
| HOME-10 | Last 14 days | Subheading, 14 bars oldest first; labels every other day plus "today" under the last bar; hover shows "Nov 9: 20 pages" (or "no reading"); a hidden table lists every day for screen readers. | C |
| HOME-11 | *Year* (so far) | Three tiles, side by side at every width: books finished this year (unknown dates don't count), pages read this year, days with reading this year. Pages count forward moves only. | U, C |
| HOME-12 | Live | Everything updates as the library changes, online or off. | C |

### 14.3 Landing (`/`, signed out)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| LAND-01 | Column | Logo (220px), "mau" in Pinyon Script, the small-caps tagline, a random quote ("text", author, title linked to its Project Gutenberg page, year), **Sign in**. The quote's space is reserved so the page doesn't jump. Footer: github.com/rri/mau · "Source code licensed under AGPL-3.0". | C, B |
| LAND-02 | Signup open | Adds **Create account**. Without a quote (offline or failed), the rest shows as is. | C |

### 14.4 Signed-out pages

| ID | Element | Behavior | Tests |
|---|---|---|---|
| AUTH-01 | Sign in | Card with the 112px logo (links to `/`), the tagline as heading, **Username**, **Password**, **Sign in** ("Signing in…" while busy). Success goes to Home. | C, B, E |
| AUTH-02 | Wrong password | The server's message in an alert; fields kept. | C, B |
| AUTH-03 | Two-factor step | "Code from your authenticator app" with the recovery-code hint and **Back**. An expired ticket returns to the password step with the message; the password is cleared. | C, B |
| AUTH-04 | Right code | Signs in; each code works once. | C, A, B |
| AUTH-05 | Links | **Forgot your password?** always; **Create an account** only when signup is open, else "New here? Ask for an invite link." | C |
| AUTH-06 | Before setup | "This instance has no admin yet…" notice; no signup link. | C, B |
| AUTH-07 | Signed in already | `/signin` goes to Home. | C |
| AUTH-08 | `?next=` | After signing in (or when already signed in), `/signin?next=/path` goes to that path on this site; anything else (another site, `//host`) goes Home. **Create an account** and signup's **Back to sign in** keep it, and **Start using mau** goes there after signing up. Sent by an app: "Sign in to continue to the app that sent you here." | U, C |
| AUTH-10 | Forgot password | Username, recovery code, new password twice; success signs in and toasts "New password set. N recovery codes left." (1 code). | C, A, B |
| AUTH-11 | Reset link | "Checking the link…", then "New password for @*name*", a note that other devices sign out and (with two-factor on) that two-factor will be turned off, the new password fields. Success signs in. | C, A, B |
| AUTH-12 | Used or expired reset link | "This link doesn't work" and why. | C, B |
| AUTH-20 | Signup page | Open: the signup flow. Invite-only: "You need an invite link…". Closed: "This instance isn't taking new accounts right now." Both with Back to sign in. | C |
| AUTH-21 | Signup flow | Three dots for the three steps. 1: username (checked 300ms after typing stops; the server's message shows in green or red), display name (defaults to the username); **Continue** only once available. 2: password twice (§AUTH-30), **Create account** ("Creating your account…"); a taken name returns to step 1. 3: ten recovery codes, **Copy all**, "I've saved these codes somewhere safe" enables **Start using mau** (goes Home). | C, B, E |
| AUTH-22 | Invite link | "*Inviter* invited you to mau." then the flow; a used or expired link explains and offers sign-in. | C, B |
| AUTH-23 | Setup link | "Set up this instance", **Create the admin account**, then the flow with the admin notice. A used link explains how to get a new one. | C, B, E |
| AUTH-30 | New password fields | "N more characters needed." under 10; "The two don't match."; **Show password**; the submit button waits for a valid pair. The server also refuses common passwords. | C, A, B |

### 14.4a Connecting an app (`/oauth/authorize` → `/authorize/<request>`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| AUTH-40 | Signed out | Goes to `/signin?next=/authorize/<request>` and comes back. | C |
| AUTH-41 | Account, then scopes | Card titled "Connect an app": "*host* wants to use your mau account.", "Signed in as *name* @*username*", **Continue as *name***, **Use another account**. Then "Allow *host*?": the app's own name as "calls itself “…”" beside the address, "wants access to:", the scopes as chips under READ and READ & MODIFY (notes highlighted, with "Your notes are private: only you see them, unless you publish them."), "Once you allow access, you'll be redirected to *host*. You can disconnect it at any time in Settings › Access Tokens…", **Deny** and **Allow**, **Back**. Tab title "Connect an app · mau". | C, B |
| AUTH-42 | Allow | Asks for the password (and code) unless confirmed in the last 10 minutes, then goes back to the app with `code`, `state` and `iss`. | C, A, B |
| AUTH-43 | Deny | Goes back to the app with `error=access_denied`. | C, A |
| AUTH-44 | Use another account | Signs out (deleting this device's copy) and signs in again with `next`. | C |
| AUTH-45 | Expired, local | An answered or 10-minute-old request, on opening it or on pressing Allow or Deny: "This request has expired" and Go to Home. An app on this computer: "This app is running on this computer (*host*), not on a website." | C |
| AUTH-46 | Bad links | An unusable app address or return address, or a blocked app: mau's own error page (logo, the reason, "Go back to the app…", Go to mau, site footer), never a redirect. Other problems (unknown scope, no PKCE, no state) go back to the app as OAuth errors. | A, B |

### 14.5 Reading (`/reading`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| READ-01 | List | Unfinished books: active (tinted, accent edge) by the reader's order, then inactive (dimmed covers, grey titles). | C, U, E |
| READ-02 | Row | Drag handle, cover and title (link), authors, the progress slider, then "page X of Y" (a button) with "+N page(s) today", "last read *ago*", or "no progress yet"; never-started: "Not started" and "added *ago*". | C |
| READ-03 | Controls | The progress slider (drag, or arrow keys: one page or 1%) moves a started book on or back, saving on release with an undo toast. Active: finish, pause (to the top of the inactive books). Inactive: finish, play (resume at the end of the active books). Each shows an undo toast. | C, U, B, E |
| READ-04 | Page editor | The page button opens "page [ ] of [ ]" with Save, focused and selected; Enter or leaving the fields saves, Escape cancels. Saving moves forward or back ("Moved back to page N"), changes the total, and finishes the book at the total. | C, U, B |
| READ-05 | First start | Play on a never-started book opens inline "How many pages does your copy have?" (empty, focused), "Catalog lists N pages" fills it, an invalid number says "Enter the number of pages in your copy.", **Start reading** starts at page 0. | C, B |
| READ-06 | Search | "Search title or author"; while typed, "N of M books" and **Clear search**; drag handles hide (their column stays). Starts empty each visit. | C, B |
| READ-07 | No match | "No books you're reading match "*q*"." | C |
| READ-08 | List only | No layout switch; the grid is the Catalog's. | C |
| READ-10 | Status | Next to the title: "Offline · N unsynced" or "Syncing…". | C |
| READ-11 | Empty | "Welcome, *name*." with Add and Import; no search or layout toggle. | C |
| READ-12 | Loading | "Loading your library…". | C |
| READ-13 | Keyboard reorder | ↑ and ↓ on a drag handle move the book one place within its group; never across groups. | C |
| READ-14 | Long lists | 60 books are drawn, then 60 more near the end (or **Show N more**); search covers every book and starts again from the top; dragging works among the books drawn. Back from a book keeps the books drawn and the scroll position. | C |
| READ-15 | Percent | Setup offers **Don't know? Track by percent**; the row shows "N%" and "+N% today"; the editor has percent and the copy's page count, **Count pages instead** (once a count is entered) and, for pages, **Track by percent instead**. | C, U, A |
| READ-16 | Reading buttons | The same round, same-size buttons wherever a book has them (§4), right-aligned: active finish, pause; inactive finish, start (or resume). Finish: today, undo toast, no reading logged. | C, U |
| READ-ACT-01…13 | Actions | Up arrow, set pages (clamped 0…total), finishing and its undo, pause, resume, start, re-read, Finish (READ-ACT-10, 11), percent (12), switching units (13): the exact changes and toasts. | U |
| READ-DRAG-01…05 | Drag rules | §4 ordering rules for every drop position; a never-started book dropped among active books asks for its pages first. A drop label shows "Move here", "Activate here", "Start here", or "Stays active: goes to end of active". | U (rules); the pointer gesture: — |

### 14.6 Catalog (`/catalog`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| CAT-01 | List | Every book, recently added first: cover, title, authors, state ("Currently Reading · page X of Y" or "Currently Reading · 42%", "Shelved" with progress if started, "Read · date", or "Read" when the date isn't known), up to two #tags, its libraries by name, a shelf icon "You own a copy". The header's **Libraries** link. | C, E |
| CAT-02 | Filters | **Filters** (aria-expanded; "Filters, N on" with a count badge when some are in use) opens the panel: Reading state chips (all on), Libraries (CAT-10), **Owned only**, Tags (all chosen tags must match); with search they combine. Filters in use show under the search as removable chips ("Remove filter *x*") with **Clear filters**; closing the panel keeps them. The count reads "N books" or "n of N books". | C, E |
| CAT-03 | Tag chips | In the panel, alphabetical; shown only when there are tags. | C |
| CAT-04 | Search | Title or any author, ignoring case. | C, B |
| CAT-05 | Empty results | No state chosen: "Select Currently Reading, Shelved, or Read to see books."; otherwise "No books match these filters." | C |
| CAT-06 | Sort | Recently added, Title (ignores The/A/An), Author (first author's surname, then title), Recently read. Remembered on this device. | C, U |
| CAT-07 | Grid | Cover with a "Read" label (finished; a word, as ticks mean chosen) or an active dot (top left) and an owned badge (top right); a progress strip whose space is always kept; the title. The link's accessible name adds authors, state and ownership. | C |
| CAT-08 | Empty catalog | "Your catalog is empty." with **Add a book**; the header + always opens Add. | C |
| CAT-09 | Long lists | As READ-14: 60 at a time, more near the end or with **Show N more**; the count, search, filters and sort cover every book; a new search, filter or sort starts from the top. | C |

### 14.6a Libraries (`/catalog/libraries`, `/catalog/libraries/<id>`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| LIB-01 | List | Each library: name (shared: people icon, "with *names*"), **Default**, "N books", a link to its page; every sync brings the whole list. | C, A |
| LIB-02 | New library | A name (refused: empty, over 60 characters, one of yours already, over 20 libraries); **Create library** makes it, toasts "Created *name*" and opens it. Offline: "Libraries need a connection." | C, A, B |
| LIB-03 | A library's page | Its books, **Default** or **Make default**, **Rename** (for everyone; "Renaming it renames it for everyone who owns it." when shared), **Owners** (you marked). Someone else's: "This isn't one of your libraries." | C, A |
| LIB-04 | The default library | "New books are added to this library by default."; **Leave library…** is disabled: "You cannot leave your default library. Make another library your default first." (with no other library: "Create another library and make it your default first."). The server refuses it too ("…Make a different library your default first."). | C, A |
| LIB-05 | Leaving | §5a: the sole-owner warning; an empty library's dialog just **Cancel** and **Leave library** (nothing to copy); otherwise the dialog's question, **Copy all my books** with its library (disabled when not copying), **Don't copy any books** with how many would be lost. Copying sends `with_copies` from a library of one's own, `all` from a shared one; not copying, `none`. A book already there stays one; with nobody left the library goes. Toast, then the libraries. | C, A, B |
| LIB-06 | Default library | Settings › Account's "New books go to" and a library's **Make default** set it, after "Make *name* your default library?" (always; Cancel changes nothing, and in Settings puts the choice back); an invite link for the default library first asks "Share your default library?". | C |
| LIB-07 | Co-owners | Someone leaving a library others own: the others keep it and its books, less the copies taken along (they see them go). | A |
| LIB-08 | Invites | A library's **Invites**: a note per link (required, unique among those out), **Create invite link** copies it; pending links show their expiry, maker and link, **Copy link**, **Revoke**; answered or ended ones say how and when. Only owners see or make them (others: not found). Links last 7 days; up to 100 out per library; leaving revokes one's own; ended ones are deleted 30 days after ending (hourly, and before listing). | A, C, B |
| LIB-09 | Joining | `/join/<token>`: sign in first and back; **Continue as *name*** / **Use another account**; "Co-own *library*?" with books and owners; **Accept** makes the reader an owner (the library's books, copies and manual entries reach them with the next sync; a book they had stays one, keeping their data), **Decline** ends the link; used, declined, revoked, expired and unknown links say so; an owner is offered the library. | A, C, B |
| LIB-10 | Co-owners' history | One owner taking a book out of a shared library: the others with their own data on it keep it, in their default library; those without lose it, as does the one who took it out. | A |
| CAT-10 | Library filter | With two or more libraries: the **Libraries** dropdown ("All libraries", a name, "N libraries"; checkboxes, shared ones marked; Escape or a click outside closes it); filtering keeps books in any library ticked; the count reads "n of N". | C |
| CAT-11 | Choosing books | A checkbox on every book ("Choose *title*"; in the grid, on the cover's bottom corner). At the head of the list, one for all ("Choose all N" / "Clear the choice"; a dash when some are chosen), "N chosen" in place of the count, and the **File in…** picker (disabled until a book is chosen): each library ticked when all the chosen books are in it, a dash when some are, empty when none are. Ticking adds those not in it; unticking removes them all, naming first in a dialog the books that would leave the catalog: "Remove this book from your catalog?" / "Remove books from your catalog?", "Removing this book (these books) from all libraries permanently deletes its readings, rating (their readings, ratings), notes, copies and tags. Proceed?", the books listed (more than 11: the first five, "… and N more books", the last five), **Cancel**, **Skip this book** / **Skip these** (when other chosen books stay in the catalog: takes only those out), **Remove**. **Manage libraries** opens Libraries. Changed rows are highlighted for a moment (an outline with reduced motion); toasts "Added N books to *library*", "Removed N books from *library*[; M left your catalog]". A new search or filter clears the choice. | C, B |

### 14.7 Book page (`/catalog/<id>`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| BOOK-01 | Header | Cover, title (h1), authors, "Translated/Edited/Illustrated by *name*", "First published *year*". | C |
| BOOK-02 | Trail | *Origin* › *title*; the origin link goes back in history when the reader came straight from it (keeping its scroll and filters). | C, B |
| BOOK-03 | Not in the catalog | "This book isn't in your catalog." with "Back to *origin*". | C |
| BOOK-04 | Private entry | "Only you can see this entry" ("Only the owners of its libraries can see this entry" when one is shared; or "Suggested for the shared catalog"); ⋯ › **Suggest for shared catalog** toasts that an admin will review it. | C |
| BOOK-05 | ⋯ menu | Edit details, (Suggest); closes on any click outside. Libraries are changed with **File in…** (BOOK-35). | C |
| BOOK-06 | Edit details | Title, "Authors, separated by commas", cover image; saved only for this reader. "You've edited these details. Reset to catalog" undoes all three. | C |
| BOOK-10 | Status | Pill (Currently Reading, Shelved, Read), the progress slider (a full, fixed bar once finished), "page X of Y" (or "42%") button, "+N page(s) today" (or "+N% today"); the reading buttons (READ-16), or Re-read. | C |
| BOOK-12 | Page editor | Current and total page with Save and Cancel. | C |
| BOOK-13 | Start | Asks for the pages like READ-05. | C |
| BOOK-14 | Finished | The pill says Read; the status line only the date (nothing when it isn't known); Re-read starts a new reading at page 0 with the same total. | C, U |
| BOOK-16 | Percent | "42%", the slider steps by 1%, history lines "30% → 40%"; percent adds days read but no pages; the calendar shades percent-only days by percent. | C |
| BOOK-20 | Rating | Five stars (a radio group); choosing the current rating again clears it. | C, B |
| BOOK-21 | Notes | "Private notes about this book"; saved 0.7 seconds after typing stops, then "Saved" by the heading. | C, B |
| BOOK-22 | Tags | Chips with ×; "+ add tag" suggests existing tags (§14.12) or creates one. | C, B |
| BOOK-23 | Copies | Heading "Copies · owned" when there are copies; each: format, location (or "No location"), its library, edition line, ×. Without copies: "You don't own a copy…". **+ Add copy**: format, edition (the work's editions or "Unknown edition", the default), location, library (those holding the book: the default if it does, else the first). Removing toasts "Copy removed". | C, B |
| BOOK-30 | Reading activity | "N day(s) read · N page(s) · N reading(s)" (days and pages only when some were logged), the calendar when there are reading days (one row per year with reading, plus this year while reading; shaded 1–9 / 10–24 / 25–49 / 50+; "Less … More"; hover shows the day), then each reading newest first ("Reading N" and its dates, BOOK-17; the newest open) with its days newest first ("page a → b +n", rewinds as "moved back page a → b"). | C |
| BOOK-17 | Reading dates | A reading's heading: "Oct 1, 2026 – Oct 28, 2026", "Oct 1, 2026 – now", "Finished Oct 28, 2026" (start unknown), "Started Oct 1, 2026" (finished, date unknown), "Finished" (neither known). A finished reading with nothing logged says "No pages logged" (unfinished: "No progress yet"), left-aligned with the heading. | U, C |
| BOOK-18 | Finish date | A finished reading whose finish date isn't known shows "Finished on [date] Save date" under its days (no later than today, nor before its start). Saving sets the date and logs the whole book read that day: to 100%, or to the last page (from the start when nothing was logged). Undo toast. | C |
| BOOK-19 | Delete reading | Each reading has "Delete reading"; a dialog asks first ("…with N days of activity", and "the book is Shelved again" for the only reading), since there's no undo. Deleting an active book's current reading makes it inactive; a finished book whose readings are all deleted is Shelved. | C |
| BOOK-31 | No progress | "No progress yet" in a reading; "No reading yet." for a never-started book. | C |
| BOOK-33 | Out of its only library | Unticking its only library in **File in…** asks "Remove this book from your catalog?": "Removing this book from all libraries permanently deletes its readings, rating, notes, copies and tags. Proceed?", the title listed, **Cancel** / **Remove**; Remove removes it, toasts "Removed *title* from *library*", and returns to the catalog; Escape or Cancel changes nothing. | C, B |
| BOOK-34 | Out of one of several | Unticking one of its libraries takes it out of that one at once (its copies there go); it stays, and the page stays. Toast "Removed *title* from *library*". | C |
| BOOK-35 | File in… | Under the header, always: a **File in…** button (its name adds the libraries, "in Personal Library, Household"), opening the same picker as the Catalog's (CAT-11) for this one book: ticked libraries hold it, shared ones say who with; ticking one puts it there too ("Added *title* to *library*"). | C, B |

### 14.8 Add a book (`/add`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| ADD-01 | Start | Trail *origin* › Add a book; search box "Title, author, or ISBN" with **Scan**; help text; "Can't find it? Enter it manually". | C |
| ADD-02 | Results | Status line "[ISBN x ·] N result(s) from *source*, then *source* [· first error]"; each result: cover, title, authors, "*year* · N edition(s)" ("Year unknown"), › or **In your catalog**. | C, B |
| ADD-03 | Bad ISBN | A mistyped check digit is caught before searching. | C, U |
| ADD-04 | No results, errors | "No books found for "*q*"."; a failed search shows its message. | C |
| ADD-05 | Offline | "Searching the catalog needs a connection. You can still enter a book by hand." | C |
| ADD-10 | Sheet | Cover, title, authors · year; Edition (loading, then the provider's list; "Not sure / choose later" unless an ISBN picked one); **Library** (always; the default to start; shared ones marked, with "with …" under it); **I own a copy** reveals Format (the edition's binding) and Location; Tags. An ISBN with one result opens it straight away. | C |
| ADD-11 | Add | **Add to *library***: the book goes into that library, at the top of the inactive books, with its tags and copy; toast "Added *title* to *library*, at the top of your inactive books[, with a copy]" with View; the sheet closes, the search stays. | C, B (network) |
| ADD-12 | Already in the catalog | "Already in your catalog, in *libraries*." and **Open its page**. A library holding it (marked "has it"): **Add copy**, with I own a copy ticked. Another library: **Add to *library***, with a copy or not. | C |
| ADD-15 | Another library | Choosing a library that doesn't hold the book puts it there too (one book); toast "Added *title* to *library*[, with a copy]". | C |
| ADD-13 | Closing | Cancel, Escape, or a tap outside. | C |
| ADD-14 | Offline add | "Adding from the catalog needs a connection." | C |
| ADD-20 | Manual entry | Trail *origin* › Add a book › Enter a book (the middle step returns); the search carries over as the title (or the ISBN). | C, B |
| ADD-21 | Checks | "Enter at least a title and an author."; year as a number; a valid ISBN or none. | C |
| ADD-22 | Save | Private work, people with roles (+ Add another person, ×), first year, optional cover and edition details, **Library** (the default to start); "Only you will see this entry" ("Only the owners of *library*…" when shared), "unless you suggest it for the shared catalog later"; to the top of the inactive books; toast "Added *title* to *library*, at the top of your inactive books". | C, B |
| ADD-23 | Similar titles | Once per entry, online: "Is it one of these?" with matching shared works (picking one opens its sheet) and **No, add my book**. | C, B |
| ADD-24 | Cancel | Back to the search. | C |
| ADD-25 | Key tip | Without the reader's own Google Books key, a tip under the search: "Get better matches with your own Google Books key." — searches use the server's shared sources until then — with **Add a key in Settings** (`/settings/google-books`). Gone once a key is added. | C |
| ADD-30 | Scanner | Full-screen camera view with a frame; reads EAN-13 ISBNs (978/979) and searches; vibrates on success; ✕, Escape, or "Type the ISBN instead" close it; without a camera or permission it says so. | C (messages and closing); decoding: — |

### 14.9 Settings (`/settings` and personal pages)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| SET-01 | Index | Rows with chevrons: *display name* (@username), Password, Two-factor (On/Off), Sessions, Recovery codes ("N of 10 left"), Publishing ("N published"), Google Books (Own key/Off), Import & export, Access Tokens; admins: an Admin group (anchor `#admin`) with eight pages (Apps between Shared catalog and Audit log). | C |
| SET-02 | Variants | Non-admins: no Admin group; **Invites** when they may invite or have pending invites. "None left" for zero codes; "Nothing published". | C |
| SET-03 | Sign out | With unsynced changes, a dialog explains they'd be lost; otherwise (or "Sign out anyway") the session ends, this device's copy is deleted, and sign-in opens. | C, B |
| SET-10 | Account | Trail Settings › Account; display name, bio (280 characters), username with rules, time zone (with "Use *device zone*" when they differ). **Default library**: "New books go to" (saved as soon as chosen; offline, disabled, "Changing it needs a connection."). | C |
| SET-11 | Saving | Asks for confirmation when needed; a username change toasts that the old one stays reserved for 30 days; otherwise "Saved". | C, A |
| SET-12 | Cancel confirmation | "Cancelled. Nothing was changed." | C |
| SET-13 | Two-factor confirmation | The dialog also asks for an authenticator (or recovery) code. | C, A, B |
| SET-14 | Appearance | Match the system / Light / Dark, on this device only, applied at once. | C |
| SET-15 | Delete account | Offers the export first; a dialog asks to type the username (case and spaces ignored) and confirm; then the account and this device's copy are deleted and sign-in opens. A wrong name deletes nothing. | C, A |
| SET-20 | Password | New password twice; "Password changed. Other devices were signed out."; the fields clear. | C, A, B |
| SET-21 | Refused password | The server's reason. | C, A, B |
| SET-22 | Two-factor on | Confirm, then the QR code and the key in groups of four, then a code; "Two-factor is on." | C, A, B |
| SET-23 | Two-factor off | A dialog, confirmation, "Two-factor is off." | C, A |
| SET-30 | Sessions | Each browser with "This device", "Active now", "Active in the last hour", or "Last active *ago*"; Sign out per other session; Sign out all other sessions. | C, A |
| SET-31 | Failures | Failed actions show their message. | C |
| SET-32 | Recovery codes | "N of 10 codes left" with a meter; "Only N left. Generate a new set soon." at 3 or fewer; "No codes left. Generate a new set now…" at 0; recovery activity with dates or "None." | C, A |
| SET-33 | New codes | Confirm, then the codes once with **Copy all**; **Done** waits for "I've saved them". | C, A |
| SET-40 | Publishing | `/settings/publishing`. The intro: "Your books are private unless you publish them here. Anyone can see what you publish, at its own link and on your profile at *address*, and search engines may index it." Each item: name, Public, "Includes ratings and notes" / "Includes ratings" / "Includes notes" / "No ratings or notes" · /s/token, Copy link, Show/Hide ratings, Show/Hide notes, Make a new link, Unpublish. **Publish something**: What to publish, in this order: Currently Reading, Shelved, Read, Entire catalog, A library… (then **Library**, starting on the first not yet published), A tag… (then **Tag**, likewise); what's already published is greyed out, "(published)" (a kind with all its libraries or tags published: "(all published)"), and **Publish something** is disabled once everything is. Include my ratings, Include my notes. It starts on the first kind not yet published, both unticked, each time it opens. Publishing something already published: "That's already published." | C, A, B |
| SET-41 | No tags | "A tag… (no tags yet)" can't be chosen; nor a library or tag already published; "Nothing published yet." only after loading. | C |
| SET-42 | Publishing actions | Each confirms with a toast (Ratings/Notes shown or hidden, the new link, "Unpublished *name*"); failures show their message. | C, A |
| SET-43 | Google Books | Explanation; a key field (Save key tests it first); then "Key ending in …abcd" with Remove and Replace…. | C, A |
| SET-44 | Invites | Each link creates one account within 7 days and is shown once; pending invites with "Expires today/tomorrow/in N days" and Revoke; **Create invite link** when allowed. | C, A, B |
| SET-45 | No permission | "You can't create more invites right now."; no empty message while loading. | C |
| SET-50 | Access Tokens | An intro ("Third-party apps can read and change your library…"); **Connected apps**: each by address (and the name it calls itself), what it may do (chips under READ and READ & MODIFY), "Connected *date* · last used *ago*" (or "· never used"), **Disconnect**; **Personal Access Tokens**: name, first characters, what it allows (the same chips), "Expires *date*" or "Never expires", last used, **Revoke**. | C, A, B |
| SET-51 | Empty | "No apps connected. When an app asks you to sign in with mau and you allow it, it appears here."; "No tokens yet." | C |
| SET-52 | Generate a token | **Generate a token**: Name (placeholder "e.g. Reading log backup"), Expires (30 days, 90 days, a year, Never; "works until you revoke it" for Never), checkboxes under **READ** and **READ & MODIFY** (bold); **Generate token**; a name and a scope are required; the password confirmation; then the token once with **Copy token**, "I've saved it", **Done**. | C, A, B |
| SET-53 | Offline | "Apps and tokens need a connection." | C |

### 14.10 Import & export (`/settings/import`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| IMP-01 | Choose | Import from (six sources), File, the note that nothing changes until confirmed, **Read file** (asks for a file if none). | C |
| IMP-02 | Review | "N books in the file", any Google refusal note, tab chips with counts (Matched, Check match, Not found, Already in catalog); **Into the library** (the default to start); rows with title, authors · summary · #tags; Import checkbox, match choice, manual-or-skip, or "Skipped"; **Import N book(s)** counts what will come in. Saving shows progress, then "Imported N books, skipped M." and Done. | C, A, B (network) |
| IMP-03 | Corrections | Edit → Title and "Authors, separated by ;" → Search; the row stays in view on its tab. An import in progress is picked up when the page opens. | C, A |
| IMP-04 | Other CSV | Columns mapped to fields, guessed from the headers (each field once), with a sample value; Continue starts matching ("Matching books with the catalog… n of N"). | C, A |
| IMP-05 | Offline, export | "Importing needs a connection."; Spreadsheet (CSV) and Full export (JSON) always. | C, A |
| IMP-07 | mau export | Books keep their catalog link (provider and ID) and privacy across instances; a newer export version is refused. | A |
| IMP-08 | Key tip | The same tip above the import form ("Imports match your books on Open Library until you add…"). | C |
| IMP-06 | Failure | "Saving stopped: *reason*" with Done. | C |

### 14.11 Admin (`/settings/admin/…`)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| ADM-01 | Guards | Non-admins: "Only admins can see this." (the API refuses them too); offline: "Admin pages need a connection." | C, A |
| ADM-02 | Trail | Settings › Admin (`/settings#admin`) › page. | C, B |
| ADM-10 | Users | Cards: display name @username, Admin and Suspended pills, "N book(s)"; Make/Remove admin, Suspend/Unsuspend, Reset link, Delete. The last active admin can't be demoted, suspended, or deleted; nobody can suspend or delete themselves here. | C, A |
| ADM-11 | Delete | A dialog (wording for 0, 1, or N books), then password confirmation, then "Deleted @*name*". | C, A |
| ADM-12 | Reset link | A dialog explaining it, confirmation, then the one-time link (24 hours) with Copy and Done. | C, A, B |
| ADM-13 | Admin, suspend | Granting admin needs confirmation; suspending signs the person out everywhere. | C, A |
| ADM-20 | Signup & invites | Who can sign up (Open, Invite only, Closed) and who can invite (Admins only, Every user with a limit), each saved as soon as chosen; then the invite list. | C, A |
| ADM-21 | Providers | Ordered cards with up/down chevrons, a key field (never shown back; "Key saved (type to replace)"), On (only with a key when one is needed), Save. | C, A |
| ADM-30 | Review queue | Each suggestion: title, "from @owner", people · year, editions; "Possibly the same as *title* (*year*). Merge into it"; Edit, then add; Add to shared catalog; Decline. | C, A |
| ADM-31 | Empty queue | "No suggestions waiting." after loading. | C |
| ADM-32 | Shared catalog | Find by title, author, or ISBN; cards with people · year · N edition(s); Edit (title, people, year) saves for everyone and is audited; Replace cover; each edition editable; "No books in the catalog match "*q*"." | C, A |
| ADM-40 | Audit log | Time and "*actor* *action*", newest first, 200 at a time with **Older** (by entry, so nothing is skipped). | C, A |
| ADM-41 | Empty log | "Nothing recorded yet." after loading. | C |
| ADM-42 | Stats | Users, books, shared works, private entries, cover and database sizes. | C |
| ADM-50 | Apps | Each connected app by address, the name it calls itself, its full address when it has a path, "Connected by N people · first connected *date* · last used *ago*" (never who; a blocked app's line starts "First connected"); blocked ones with a Blocked pill and **Unblock**. "No apps connected yet." | C, A, B |
| ADM-51 | Block | A dialog: "Block *host*?", how many people are disconnected, that no app at that address can be connected until unblocked and that unblocking reconnects nobody; recorded in the audit log. | C, A, B |

### 14.12 Shared pieces

| ID | Element | Behavior | Tests |
|---|---|---|---|
| UI-10 | Confirm it's you | Password (and code with two-factor); a wrong one shows the server's message; once confirmed the action runs again; valid 10 minutes. | C, A, B |
| UI-20 | Tag input | Combobox: existing tags containing the text (any case), starts-with first, up to 8, then "Create new tag #x" or "Already tagged #x"; arrows move, Enter picks, Escape clears; a leading # is ignored. | C |
| UI-30 | Covers | The real cover (small, medium, large), lazy-loaded; a generated cover (colors from the title, title and author lettered) when there's none or it fails to load. Hidden from screen readers. | C |
| UI-31 | Bar chart | Bars from a shared baseline scaled to the largest, zero bars flat, the current bar highlighted, hover tips, and a hidden table. | C |
| DATA-01…07 | Book info | State, overrides, ownership, tag order, deleted books, Reading order, pages today, search matching. | U |
| SYNC-01…06 | Device copy | §11: changes show at once and sync shortly after; offline they wait (also across reloads) and go when the connection returns, even if it returns during a failing attempt; rejected changes are dropped with a toast; a revoked session wipes the device and opens sign-in; syncs fetch only what changed. | C, A, E |
| SYNC-07 | New device | Not ready (pages say "Loading your library…") until the first page of its download arrives, or the download fails; a device that synced before, or part-way through its download, shows its copy at once. | C, A |
| SYNC-09 | Download | A new device downloads its library in pages of 200 books (active books first, then all by ID; live rows only), showing each page as it comes, with "Downloading your library · N of M books" and a progress line at the top. Changes made meanwhile wait until it's done; a reload resumes where it stopped; then it syncs from where the download started. | C, A |
| SYNC-08 | Quiet syncs | A sync that brings nothing keeps the same view, so screens don't redraw every minute. A sync still running when the copy closes (signing out) is ignored. | C |
| SYNC-10 | Libraries | Every sync and download page carries the reader's whole list of libraries (names, the default, owners); copies of a library no longer listed go from the device. A device's copy from before libraries (store version 1) is downloaded again once, keeping changes not yet sent. | C, A |

### 14.13 Public pages (server-rendered)

| ID | Element | Behavior | Tests |
|---|---|---|---|
| PUB-01 | Profile `/u/name` | Display name, @username, bio, then each published item (§9) as a gallery with "See all N"; no ratings or notes. Nothing published, unknown, or suspended: "Nothing here" (404), "…or is no longer published". | A, B |
| PUB-02 | Item `/s/token` | §9: the same gallery for every item, each tile with its status and a link to the book's page; a new link retires the old one. | A, B |
| PUB-03 | Branding | Every public page starts with the icon (in the page itself, no request of its own) and "mau" in Pinyon Script, linking to `/`; no "Shared from" line; sent `no-cache`. No axe violations in light and dark, phone and desktop. | A, B |
| PUB-04 | Book `/s/token/book` | §9: trail, cover, title, authors; Status, Rating and Notes always, saying "Not rated", "No notes" or "Not published" when there's nothing to show (notes escaped, line breaks kept). Only the item's own books. | A, B |
| PUB-05 | Shelved and libraries | A Shelved item holds the unfinished books not being read; a library item, that library's books, titled with its name. Only one's own libraries; leaving a library unpublishes it. | A |

### 14.14 Server responsibilities with no screen

| ID | Behavior | Tests |
|---|---|---|
| SRV-01 | Every endpoint except sign-in, signup, the setup check, invite and reset lookups, status, health, and quotes answers 401 when signed out; admin endpoints answer 403 to others. | A |
| SRV-02 | State-changing requests from other sites are refused; security headers and a CSP on every response. | A |
| SRV-03 | Rate limits on sign-in, codes, recovery, and confirmation; repeated wrong codes lock the account for a while. | A |
| SRV-04 | Sync: field-level last-writer-wins, progress chains, tombstones, other users' rows untouchable, invalid batches rejected whole. | A, U |
| SRV-05 | Exports contain only the reader's own books, notes included. | A |
| SRV-17 | Catalog and libraries: every reader has a Personal Library, their default, and new books, manual entries and copies go there (or into another library they own, never anyone else's). A book in several of the reader's libraries is one item with `library_ids`; each copy names its `library_id`; `library.add` and `library.remove` put an item in another library or take it out (out of the last, it leaves). With two owners, a book in their library is an item for each (reading, rating, notes, tags their own) and its copies are shared; one owner's other libraries stay theirs. Manual entries: seen by the owners of libraries holding them, handed on when their library goes. One item per book per reader (a unique index): a second item for the same book from a device (two offline) is recorded as merged into the first, so the device drops it and its later changes (readings, ratings, tags, copies) reach the first; import skips a book already there, even twice in one file; the admin's merge merges a reader's two items. The admin's queue names who entered a suggestion; merging combines a library's holdings. Migration 13 puts every existing book, copy and manual entry in its reader's Personal Library with nothing lost. | A, U |
| SRV-10 | `/api/v1` takes bearer tokens only and the cookie API takes cookies only; no token reaches anything outside `/api/v1`, an admin's included. | A |
| SRV-11 | Every `/api/v1` endpoint and field checks its scope (403 `insufficient_scope` with `WWW-Authenticate`; publishing notes also needs notes:read); a book's `rating`, `notes`, `copies` and `reading` appear only with their read scopes; another reader's rows answer 404. | A |
| SRV-16 | API books list their work's editions (books:read); a book can be added by ISBN (the shared catalog first, then the providers as a search asks them) and with a copy in the same request (copies:write), whose edition defaults to the ISBN's. A copy's edition must be one of its book's (shared or the reader's own): the API refuses another; sync stores it as an unknown edition. | A |
| SRV-12 | API writes become the app's own sync operations (server clock, same validation and conflict rules) and reach devices with their next sync; reading actions follow §4 (start/resume/re-read, pause, finish, progress that finishes at the total). | A |
| SRV-13 | CORS: `/api/v1`, `/oauth/token`, `/oauth/revoke` and the discovery document allow any origin without credentials, errors included; the cookie API sends no CORS headers and keeps its origin check. | A |
| SRV-14 | OAuth: exact PKCE (S256), codes for 60 seconds and once (a reused code ends the access it gave), refresh tokens once (a reused one ends the app's access), redirects only to the app's origin or addresses its metadata lists (loopback, app schemes), `iss` on every answer, blocked addresses refused. | A, U |
| SRV-15 | Tokens: only hashes stored; recovery and reset links end all of an account's tokens; suspension pauses them; per app and person at most 20 live access and 50 spent refresh tokens are kept; expired tokens are deleted hourly; 120 requests a minute per token, 60 a minute per address at the token endpoint and authorize. | A |
| SRV-16 | The API knows libraries: books' `library_ids`, copies' `library_id`, `GET /libraries`, filing a book into or out of a library (out of its last needs books:delete), `library_id` on adding a book or copy, `?library=` on the list; only the reader's own libraries (others: not found). | A |

## 15. Verification

| Layer | Where | Runs with | Count (2026-11-29) |
|---|---|---|---|
| U: unit | `web/src/lib/*.spec.ts`, `*.svelte.test.ts` for runes modules; Rust `#[test]` | `npx vitest run`, `cargo test` | part of the counts below |
| C: page and component | `web/src/**/*.svelte.test.ts` (jsdom, Testing Library, mock library in `web/src/test/fixtures.ts`, mock API by route) | `npx vitest run --project client` | 277 web tests in all |
| A: API | `crates/mau-server/src/**` tests against a temporary SQLite database (`app_tests.rs`, `access_tests.rs`, and per module) | `cargo test` | 299 Rust tests |
| B: Firefox | `web/browser-tests/` (headless Firefox via puppeteer-core, throwaway seeded servers on free ports; axe-core for WCAG 2.1 AA) | `just browser-test` | 42 steps (+1 with `MAU_BROWSER_NETWORK=1`) |
| E: Playwright | `web/e2e/` (Chromium) | `just e2e`, and in CI | 5 |

`just test` runs the unit, page, and API tests with type checks. Every
behavior above has at least one automated test, except:

- **Camera barcode decoding** (ADD-30): needs a camera; the scanner's messages
  and closing are tested, and decoded text goes through the tested ISBN check.
- **The drag gesture** (READ-DRAG): the drop rules are unit-tested; the
  pointer tracking and drop label aren't (jsdom has no layout; Playwright
  could cover it in CI).
- **Real provider calls**: catalog search and import matching call Open
  Library, Google Books, Hardcover, and ISBNdb. Open Library parsing is tested
  against answers recorded on 2026-11-11, and Google Books against its recorded
  refusals (quota, bad key) and a hand-made volume
  (`crates/mau-server/src/providers/testdata/`). Hardcover and ISBNdb need keys
  and have no recorded answers. The order of providers and the fall-back on
  thin results aren't tested. The live Open Library flow runs in the Firefox
  suite only with `MAU_BROWSER_NETWORK=1` (it passed on 2026-11-11).
- **Installing as an app, and the service worker's cached app shell and
  covers**: offline sync is covered by the Playwright offline test, but
  opening the app with no connection at all isn't.
- **Drawing more on scroll, and the scroll position after Back** (READ-14,
  CAT-09): the page tests use **Show N more** (jsdom has no scrolling); the
  scrolling and Back were checked by hand in Firefox with a 1,028-book
  library.
- **The floating tab bar on iPhone Safari** (SHELL-03): checked in Firefox at
  phone width; Safari's own bottom bar and the home indicator only on a
  real iPhone.
- **Pixel layout**: checked by eye from screenshots; no visual-diff tests.
- **Fetching an app's metadata document from the internet**: the tests stand
  in a document; the resolver's address rules are unit-tested. The Firefox
  suite's `api` steps sign in from a real static app on a second localhost
  port (consent, PKCE, CORS, no cookies), so they cover apps on this
  computer, not an `https://` app.
