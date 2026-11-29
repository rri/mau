//! Public pages, rendered on the server so they work without JavaScript and
//! can be indexed: a user's profile (`/u/<username>`) listing everything they
//! publish, each published item's own page (`/s/<token>`), and each of its
//! books (`/s/<token>/<book>`).

use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use maud::{DOCTYPE, Markup, PreEscaped, html};

use crate::app::AppState;
use crate::error::ApiResult;

/// Books shown per section on the profile before "See all": two full rows
/// of five (phones, three across, show nine when there are more).
const PREVIEW: usize = 10;

struct Owner {
    id: String,
    username: String,
    display_name: String,
    bio: String,
}

/// A published item.
#[derive(sqlx::FromRow)]
struct Published {
    user_id: String,
    kind: String,
    tag: Option<String>,
    library_id: Option<String>,
    /// The library's name (kind library).
    library_name: Option<String>,
    include_ratings: bool,
    include_notes: bool,
    token: String,
}

struct Item {
    id: String,
    title: String,
    authors: String,
    cover: Option<String>,
    status: Status,
    /// None when the item doesn't publish ratings; Some(0) when unrated.
    rating: Option<i64>,
    /// None when the item doesn't publish notes; Some("") when there are none.
    notes: Option<String>,
}

/// Where a book stands, as the public may see it: pages only for books
/// being read, as on the profile.
enum Status {
    Shelved,
    Reading { pos: i64, total: i64, percent: bool },
    Finished(Option<String>),
}

impl Status {
    fn text(&self) -> String {
        match self {
            Status::Shelved => "Shelved".into(),
            Status::Reading {
                pos, percent: true, ..
            } => format!("Currently Reading · {pos}%"),
            Status::Reading { pos, total, .. } => {
                format!("Currently Reading · page {pos} of {total}")
            }
            Status::Finished(Some(d)) if d != crate::importer::UNKNOWN_DATE => {
                format!("Read · {}", month_year(d))
            }
            Status::Finished(_) => "Read".into(),
        }
    }

    /// How far along, for the progress strip: only while reading.
    fn progress(&self) -> Option<i64> {
        match self {
            Status::Reading { pos, total, .. } if *total > 0 => Some(100 * pos / total),
            _ => None,
        }
    }
}

fn month_year(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let m: usize = date.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    format!(
        "{} {}",
        MONTHS[m.clamp(1, 12) - 1],
        date.get(..4).unwrap_or("")
    )
}

fn title_of(s: &Published) -> String {
    match s.kind.as_str() {
        "active" => "Currently Reading".into(),
        "shelved" => "Shelved".into(),
        "finished" => "Read".into(),
        "catalog" => "Catalog".into(),
        "library" => s.library_name.clone().unwrap_or_else(|| "Library".into()),
        _ => format!("#{}", s.tag.as_deref().unwrap_or("")),
    }
}

/// The books in a published item, in display order. Ratings and notes come
/// only when the item publishes them.
async fn items(state: &AppState, s: &Published) -> sqlx::Result<Vec<Item>> {
    let owner = s.user_id.as_str();
    // Each book with its latest reading.
    let rows: Vec<(String, Option<String>, Option<String>, Option<String>, Option<String>, i64, Option<String>, Option<i64>, Option<i64>, i64, bool, String, Option<String>, String, Option<String>)> =
        sqlx::query_as(
            "SELECT w.title, b.title_override, b.authors_override,
                    COALESCE(b.cover_override, w.cover),
                    (SELECT group_concat(name, ', ') FROM (SELECT name FROM work_people p WHERE p.work_id = w.id AND p.role = 'author' ORDER BY position)),
                    b.rating, r.finished_on, r.pos, r.total, b.added_at, b.active, b.id, r.unit, b.notes, b.rank
             FROM books b JOIN works w ON w.id = b.work_id
             LEFT JOIN readings r ON r.id = (SELECT MAX(id) FROM readings x WHERE x.book_id = b.id AND x.deleted = 0)
             WHERE b.user_id = ? AND b.deleted = 0",
        )
        .bind(owner)
        .fetch_all(&state.db)
        .await?;
    // The books in the tag, or the library.
    let chosen: Vec<String> = match (s.kind.as_str(), &s.tag, &s.library_id) {
        ("tag", Some(t), _) => {
            sqlx::query_scalar(
                "SELECT book_id FROM book_tags WHERE user_id = ? AND tag = ? AND present = 1",
            )
            .bind(owner)
            .bind(t)
            .fetch_all(&state.db)
            .await?
        }
        ("library", _, Some(l)) => sqlx::query_scalar(
            "SELECT b.id FROM books b JOIN holdings h ON h.work_id = b.work_id AND h.deleted = 0
                 WHERE b.user_id = ? AND b.deleted = 0 AND h.library_id = ?",
        )
        .bind(owner)
        .bind(l)
        .fetch_all(&state.db)
        .await?,
        _ => vec![],
    };
    // (item, added at, rank)
    let mut list: Vec<(Item, i64, Option<String>)> = rows
        .into_iter()
        .filter(|r| match s.kind.as_str() {
            "finished" => r.6.is_some(),
            "active" => r.10 && r.6.is_none(),
            "shelved" => !r.10 && r.6.is_none(),
            "tag" | "library" => chosen.contains(&r.11),
            _ => true,
        })
        .map(|r| {
            let authors =
                r.2.and_then(|a| serde_json::from_str::<Vec<String>>(&a).ok())
                    .map(|a| a.join(", "))
                    .or(r.4)
                    .unwrap_or_default();
            let status = match (&r.6, r.7, r.10) {
                (Some(_), _, _) => Status::Finished(r.6.clone()),
                (None, Some(pos), true) => Status::Reading {
                    pos,
                    total: r.8.unwrap_or(0),
                    percent: r.12.as_deref() == Some("percent"),
                },
                (None, _, _) => Status::Shelved,
            };
            (
                Item {
                    id: r.11,
                    title: r.1.unwrap_or(r.0),
                    authors,
                    cover: r.3,
                    status,
                    rating: s.include_ratings.then_some(r.5),
                    notes: s.include_notes.then(|| r.13.trim().to_owned()),
                },
                r.9,
                r.14,
            )
        })
        .collect();
    match s.kind.as_str() {
        "finished" => list.sort_by(|a, b| match (&b.0.status, &a.0.status) {
            (Status::Finished(x), Status::Finished(y)) => x.cmp(y),
            _ => std::cmp::Ordering::Equal,
        }),
        // The reader's own order, as on their Reading page.
        "active" => list.sort_by(|a, b| a.2.cmp(&b.2)),
        _ => list.sort_by_key(|x| std::cmp::Reverse(x.1)),
    }
    Ok(list.into_iter().map(|(i, _, _)| i).collect())
}

const STYLE: &str = r#"
:root{--bg:#f5f7f6;--surface:#fff;--ink:#0d1512;--muted:#56635d;--line:#e1e7e4;--accent:#047857;color-scheme:light}
@media (prefers-color-scheme:dark){:root{--bg:#0a0f0d;--surface:#131a17;--ink:#e9f0ec;--muted:#95a59e;--line:#25302b;--accent:#34d399;color-scheme:dark}}
*{box-sizing:border-box}html,body{margin:0}
body{background:var(--bg);color:var(--ink);font:15px/1.5 'Instrument Sans',system-ui,sans-serif;-webkit-font-smoothing:antialiased;-moz-osx-font-smoothing:grayscale}
main{max-width:720px;min-height:100vh;margin:0 auto;padding:20px 24px 0;display:flex;flex-direction:column;background:var(--surface);border-left:1px solid var(--line);border-right:1px solid var(--line)}
a{color:var(--accent)}
.head h1{margin:0;font-size:30px;font-weight:600;letter-spacing:-.02em;line-height:1.1;text-wrap:balance}
.user{margin-top:5px;font-size:14px;color:var(--muted);letter-spacing:.01em}
.bio{position:relative;margin:20px 0 0;padding-top:18px;max-width:62ch;font-size:15.5px;line-height:1.6;text-align:left;-webkit-hyphens:auto;hyphens:auto;hyphenate-limit-chars:6 3 2;overflow-wrap:break-word;text-wrap:pretty}
.bio::before{content:"";position:absolute;top:0;left:0;width:28px;height:2px;border-radius:2px;background:var(--accent)}
.bio>*{margin:0}.bio>*+*{margin-top:.65em}
.bio ul,.bio ol{padding-left:1.3em;text-align:left}
.bio li+li{margin-top:.2em}
.bio blockquote{padding-left:12px;border-left:2px solid var(--line);color:var(--muted)}
.bio code{font:.88em/1 ui-monospace,SFMono-Regular,Menlo,monospace;padding:.15em .35em;border-radius:4px;background:var(--bg);border:1px solid var(--line);-webkit-hyphens:none;hyphens:none}
.bio a{text-underline-offset:2px;text-decoration-thickness:1px}
section{margin-top:32px;padding-top:20px;border-top:1px solid var(--line)}
h2{margin:0 0 14px;font-size:12px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;color:var(--muted);display:flex;justify-content:space-between;align-items:baseline}
h2 a{font-size:14px;letter-spacing:0;text-transform:none;font-weight:500}
.shelf{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:22px 16px;list-style:none;margin:0;padding:0}
.shelf.cut li:nth-child(n+10){display:none}
@media(min-width:560px){.shelf{grid-template-columns:repeat(5,minmax(0,1fr))}.shelf.cut li:nth-child(n+10){display:block}}
@media(min-width:560px){.bio{text-align:justify}}
.bk{display:grid;align-content:start;gap:6px;font-size:13.5px}
.cover{aspect-ratio:2/3;border-radius:5px;box-shadow:0 1px 2px rgb(0 0 0/.18),0 0 0 1px rgb(0 0 0/.06);overflow:hidden;display:grid;place-items:center;text-align:center;padding:8px;font-weight:700;font-size:12px;line-height:1.2;text-transform:uppercase;color:#f3f6f4}
.cover img{width:100%;height:100%;object-fit:cover;display:block}
.cover.img{padding:0}
.t{font-weight:600;line-height:1.3;letter-spacing:-.01em}
.d{color:var(--muted);font-size:13px;font-variant-numeric:tabular-nums}
.stars{color:var(--accent);letter-spacing:2px;font-size:18px}
a.bk{color:inherit;text-decoration:none;border-radius:6px}
@media (hover:hover){a.bk:hover .t{text-decoration:underline;text-underline-offset:2px}}
a.bk:focus-visible{outline:2px solid var(--accent);outline-offset:4px}
.strip{height:4px;border-radius:99px;overflow:hidden;margin-top:2px}
.strip.on{background:var(--line)}
.strip span{display:block;height:100%;border-radius:99px;background:var(--accent)}
.empty{color:var(--muted);padding:30px 0}
.brand{display:flex;align-items:center;gap:10px;width:max-content;margin:0 0 28px;color:var(--ink);text-decoration:none;border-radius:8px}
.brand img{display:block;width:34px;height:34px}
.brand span{font:400 42px/1 'Pinyon Script','Snell Roundhand','Apple Chancery',cursive;padding:0 .12em 6px 0}
@media (hover:hover){.brand:hover span{color:var(--accent)}}
.brand:focus-visible{outline:2px solid var(--accent);outline-offset:4px}
.trail{display:flex;flex-wrap:wrap;gap:4px 8px;margin:0 0 18px;padding:0;list-style:none;font-size:14px;color:var(--muted)}
.trail li+li::before{content:"›";margin-right:8px}
.trail a{text-underline-offset:2px}
.trail [aria-current]{color:var(--ink);font-weight:600}
@media(max-width:599px){.trail li{display:none}.trail li:nth-last-child(2){display:block}.trail li:nth-last-child(2)::before{content:"‹"}}
.book{display:grid;grid-template-columns:120px minmax(0,1fr);gap:20px;align-items:start}
.book .cover{font-size:13px}
@media(max-width:420px){.book{grid-template-columns:96px minmax(0,1fr);gap:16px}}
.fact p{margin:0}
.none{color:var(--muted)}
.note{max-width:62ch;font-size:15px;line-height:1.6;white-space:pre-line;overflow-wrap:break-word}
.site-footer{display:flex;justify-content:center;align-items:center;gap:4px 12px;margin:auto -24px 0;padding:52px 16px 20px;font-size:clamp(12px,3.2vw,13.5px);white-space:nowrap;color:var(--muted)}
.site-footer a{color:var(--muted);text-underline-offset:3px}
@media (hover:hover){.site-footer a:hover{color:var(--ink)}}
@media (max-width:359px){.site-footer{flex-direction:column;white-space:normal}.site-footer span[aria-hidden]{display:none}}
@media (max-width:760px){main{border:0}}
"#;

fn hue(s: &str) -> u32 {
    s.chars().fold(0u32, |h, c| {
        (h.wrapping_mul(31).wrapping_add(c as u32)) % 360
    })
}

/// A book's cover, hidden from screen readers: the title is always beside
/// it, and a generated cover would say it twice.
fn cover(i: &Item) -> Markup {
    match &i.cover {
        Some(hash) => {
            html! { div.cover.img aria-hidden="true" { img src=(format!("/covers/{hash}-m.jpg")) alt="" loading="lazy"; } }
        }
        None => {
            html! { div.cover aria-hidden="true" style=(format!("background:hsl({} 42% 30%)", hue(&i.title))) { (i.title) } }
        }
    }
}

/// Covers in full rows, each opening its book's page. `cut`: a profile
/// preview with more to see, so a part row is left out on phones. The
/// progress strip's space is always kept, so titles line up.
fn shelf(s: &Published, list: &[Item], cut: bool) -> Markup {
    html! {
        ul.shelf.cut[cut] {
            @for i in list {
                li {
                    a.bk href=(format!("/s/{}/{}", s.token, i.id)) {
                        (cover(i))
                        @let progress = i.status.progress();
                        div.strip.on[progress.is_some()] {
                            @if let Some(p) = progress { span style=(format!("width:{p}%")) {} }
                        }
                        span.t { (i.title) }
                        span.d { (i.authors) br; (i.status.text()) }
                    }
                }
            }
        }
    }
}

/// One published list, always as covers. On the profile each list has a
/// heading and a link to the whole list; on an item's own page the page
/// title already names it.
fn section(s: &Published, list: &[Item], limit: Option<usize>, heading: bool) -> Markup {
    let shown = limit.map_or(list, |n| &list[..list.len().min(n)]);
    html! {
        section {
            @if heading {
                h2 {
                    span { (title_of(s)) }
                    a href=(format!("/s/{}", s.token)) { "See all " (list.len()) }
                }
            }
            @if list.is_empty() {
                p.empty { "Nothing here yet." }
            } @else {
                (shelf(s, shown, shown.len() < list.len()))
            }
        }
    }
}

/// A book's rating: five stars, the chosen ones filled; or why there's none.
fn rating(r: Option<i64>) -> Markup {
    match r {
        Some(n @ 1..=5) => html! {
            p.stars role="img" aria-label=(format!("{n} of 5 stars")) {
                ("★".repeat(n as usize)) ("☆".repeat(5 - n as usize))
            }
        },
        Some(_) => html! { p.none { "Not rated" } },
        None => html! { p.none { "Not published" } },
    }
}

fn notes(n: &Option<String>) -> Markup {
    match n.as_deref() {
        Some("") => html! { p.none { "No notes" } },
        Some(t) => html! { p.note { (t) } },
        None => html! { p.none { "Not published" } },
    }
}

/// mau's icon, in the page itself: a 2 KB image isn't worth a request of
/// its own, which showed it a moment after the rest.
fn icon_data_url() -> &'static str {
    use base64::Engine;
    static URL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let svg = include_str!("../../../web/static/icon.svg");
        format!(
            "data:image/svg+xml;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(svg)
        )
    });
    &URL
}

fn page(title: &str, description: &str, body: Markup) -> Markup {
    let font = crate::web::asset_path("instrument-sans-latin-wght-normal");
    let script = crate::web::asset_path("pinyon-script-latin-400-normal");
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { (title) }
                meta name="description" content=(description);
                meta name="theme-color" content="#ffffff" media="(prefers-color-scheme: light)";
                meta name="theme-color" content="#131a17" media="(prefers-color-scheme: dark)";
                link rel="icon" href="/icon.svg" type="image/svg+xml";
                @if let Some(f) = &font {
                    link rel="preload" href=(f) as="font" type="font/woff2" crossorigin;
                    style { (PreEscaped(format!("@font-face{{font-family:'Instrument Sans';font-style:normal;font-weight:400 700;font-display:swap;src:url({f}) format('woff2')}}"))) }
                }
                @if let Some(f) = &script {
                    link rel="preload" href=(f) as="font" type="font/woff2" crossorigin;
                    style { (PreEscaped(format!("@font-face{{font-family:'Pinyon Script';font-style:normal;font-weight:400;font-display:swap;src:url({f}) format('woff2')}}"))) }
                }
                style { (PreEscaped(STYLE)) }
            }
            body {
                main {
                    // The instance's front page, as on every public page.
                    a.brand href="/" {
                        img src=(icon_data_url()) alt="" width="34" height="34";
                        span { "mau" }
                    }
                    (body)
                    // The same footer as every page of the app (web/src/lib/components/Footer.svelte).
                    footer.site-footer {
                        a href="https://github.com/rri/mau" rel="noopener" { "github.com/rri/mau" }
                        span aria-hidden="true" { "·" }
                        span { "Source code licensed under AGPL-3.0" }
                    }
                }
            }
        }
    }
}

fn html_response(status: StatusCode, m: Markup) -> Response {
    let mut res = (status, m.into_string()).into_response();
    let h = res.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(
        header::CACHE_CONTROL,
        // Checked on every view: hiding notes, a new link or unpublishing
        // must not leave the old page in a cache.
        HeaderValue::from_static("no-cache"),
    );
    res
}

fn not_found() -> Response {
    html_response(
        StatusCode::NOT_FOUND,
        page(
            "Not found · mau",
            "",
            html! { div.head { h1 { "Nothing here" } p.user { "This page doesn't exist, or is no longer published." } } },
        ),
    )
}

async fn owner_by_name(state: &AppState, username: &str) -> sqlx::Result<Option<Owner>> {
    let row: Option<(String, String, String, String)> = sqlx::query_as(
        "SELECT id, username, display_name, bio FROM users WHERE username = ? AND suspended = 0",
    )
    .bind(username.to_ascii_lowercase())
    .fetch_optional(&state.db)
    .await?;
    Ok(row.map(|(id, username, display_name, bio)| Owner {
        id,
        username,
        display_name,
        bio,
    }))
}

async fn published_by(state: &AppState, user_id: &str) -> sqlx::Result<Vec<Published>> {
    sqlx::query_as(
        "SELECT user_id, kind, tag, library_id, (SELECT name FROM libraries l WHERE l.id = library_id) AS library_name, include_ratings, include_notes, token FROM publications WHERE user_id = ? ORDER BY created_at",
    )
    .bind(user_id)
    .fetch_all(&state.db)
    .await
}

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
}

fn bio_parser(bio: &str) -> pulldown_cmark::Parser<'_> {
    pulldown_cmark::Parser::new_ext(bio, pulldown_cmark::Options::ENABLE_STRIKETHROUGH)
}

/// A bio written in Markdown, as HTML. Bios are short and typed into a
/// plain text box, so every line break is kept. Only the safe parts of
/// Markdown come through: emphasis, links (web and mail only), code, lists
/// and quotes. Raw HTML is shown as text, headings read as bold paragraphs
/// and images as their description.
fn bio_html(bio: &str) -> Markup {
    use pulldown_cmark::{Event, Tag};
    let mut out = String::new();
    // What closes each open element.
    let mut close: Vec<&'static str> = Vec::new();
    for ev in bio_parser(bio) {
        match ev {
            Event::Start(tag) => {
                let (open, end): (String, &'static str) = match tag {
                    Tag::Paragraph | Tag::HtmlBlock => ("<p>".into(), "</p>"),
                    Tag::Heading { .. } => ("<p><strong>".into(), "</strong></p>"),
                    Tag::BlockQuote(_) => ("<blockquote>".into(), "</blockquote>"),
                    Tag::CodeBlock(_) => ("<p><code>".into(), "</code></p>"),
                    Tag::List(Some(1)) => ("<ol>".into(), "</ol>"),
                    Tag::List(Some(n)) => (format!("<ol start=\"{n}\">"), "</ol>"),
                    Tag::List(None) => ("<ul>".into(), "</ul>"),
                    Tag::Item => ("<li>".into(), "</li>"),
                    Tag::Emphasis => ("<em>".into(), "</em>"),
                    Tag::Strong => ("<strong>".into(), "</strong>"),
                    Tag::Strikethrough => ("<del>".into(), "</del>"),
                    Tag::Link { dest_url, .. } => {
                        let lower = dest_url.to_ascii_lowercase();
                        if ["https://", "http://", "mailto:"]
                            .iter()
                            .any(|p| lower.starts_with(p))
                        {
                            let mut a = String::from("<a href=\"");
                            escape(&dest_url, &mut a);
                            a.push_str("\" rel=\"nofollow ugc noopener\">");
                            (a, "</a>")
                        } else {
                            (String::new(), "")
                        }
                    }
                    _ => (String::new(), ""),
                };
                out.push_str(&open);
                close.push(end);
            }
            Event::End(_) => out.push_str(close.pop().unwrap_or("")),
            Event::Text(t) | Event::Html(t) | Event::InlineHtml(t) => {
                // In a code block, line ends become breaks like everywhere else.
                let mut lines = t.split('\n').peekable();
                while let Some(l) = lines.next() {
                    escape(l, &mut out);
                    if lines.peek().is_some_and(|n| !n.is_empty()) {
                        out.push_str("<br>");
                    }
                }
            }
            Event::Code(t) => {
                out.push_str("<code>");
                escape(&t, &mut out);
                out.push_str("</code>");
            }
            Event::SoftBreak | Event::HardBreak => out.push_str("<br>"),
            _ => {}
        }
    }
    PreEscaped(out)
}

/// A bio as one line of plain text, for the page description.
fn bio_text(bio: &str) -> String {
    use pulldown_cmark::Event;
    let mut out = String::new();
    for ev in bio_parser(bio) {
        match ev {
            Event::Text(t) | Event::Code(t) | Event::Html(t) | Event::InlineHtml(t) => {
                out.push_str(&t)
            }
            Event::SoftBreak | Event::HardBreak | Event::End(_) => out.push(' '),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn header(o: &Owner) -> Markup {
    html! {
        div.head {
            h1 { (o.display_name) }
            div.user { "@" (o.username) }
            @if !o.bio.trim().is_empty() { div.bio { (bio_html(&o.bio)) } }
        }
    }
}

/// `GET /u/<username>`
pub async fn profile(
    State(state): State<AppState>,
    Path(username): Path<String>,
) -> ApiResult<Response> {
    let Some(owner) = owner_by_name(&state, &username).await? else {
        return Ok(not_found());
    };
    let published = published_by(&state, &owner.id).await?;
    // Until something is published, the profile doesn't exist publicly, so
    // names and bios can't be looked up.
    if published.is_empty() {
        return Ok(not_found());
    }
    let mut sections = Vec::new();
    for s in &published {
        let list = items(&state, s).await?;
        sections.push(section(s, &list, Some(PREVIEW), true));
    }
    let body = html! {
        (header(&owner))
        @for s in sections { (s) }
    };
    let description = match bio_text(&owner.bio) {
        t if t.is_empty() => format!("{}'s books on mau", owner.display_name),
        t => t,
    };
    Ok(html_response(
        StatusCode::OK,
        page(
            &format!("{} (@{}) · mau", owner.display_name, owner.username),
            &description,
            body,
        ),
    ))
}

/// `GET /s/<token>`
pub async fn item(State(state): State<AppState>, Path(token): Path<String>) -> ApiResult<Response> {
    let Some((s, username, display_name)) = published(&state, &token).await? else {
        return Ok(not_found());
    };
    let list = items(&state, &s).await?;
    let title = format!("{} · {display_name}", title_of(&s));
    let body = html! {
        div.head {
            h1 { (title_of(&s)) }
            div.user { a href=(format!("/u/{username}")) { (display_name) " (@" (username) ")" } }
        }
        (section(&s, &list, None, false))
    };
    Ok(html_response(
        StatusCode::OK,
        page(
            &format!("{title} · mau"),
            &format!("{} books", list.len()),
            body,
        ),
    ))
}

/// `GET /s/<token>/<book>`: one book of a published item, with its status,
/// and its rating and notes as far as the item publishes them. Every part is
/// always there, saying so when there's nothing to show.
pub async fn book(
    State(state): State<AppState>,
    Path((token, book_id)): Path<(String, String)>,
) -> ApiResult<Response> {
    let Some((s, username, display_name)) = published(&state, &token).await? else {
        return Ok(not_found());
    };
    // Only the item's own books: anything else is as good as unknown.
    let Some(b) = items(&state, &s)
        .await?
        .into_iter()
        .find(|i| i.id == book_id)
    else {
        return Ok(not_found());
    };
    let body = html! {
        nav aria-label="Breadcrumb" {
            ol.trail {
                li { a href=(format!("/u/{username}")) { (display_name) } }
                li { a href=(format!("/s/{}", s.token)) { (title_of(&s)) } }
                li { span aria-current="page" { (b.title) } }
            }
        }
        div.book {
            (cover(&b))
            div.head {
                h1 { (b.title) }
                div.user { (b.authors) }
            }
        }
        section.fact { h2 { "Status" } p { (b.status.text()) } }
        section.fact { h2 { "Rating" } (rating(b.rating)) }
        section.fact { h2 { "Notes" } (notes(&b.notes)) }
    };
    Ok(html_response(
        StatusCode::OK,
        page(
            &format!("{} · {display_name} · mau", b.title),
            &format!(
                "{} by {}, from {display_name}'s books on mau",
                b.title, b.authors
            ),
            body,
        ),
    ))
}

/// A published item by its link, with its owner's username and display
/// name; none when there's no such link or the owner is suspended.
async fn published(
    state: &AppState,
    token: &str,
) -> sqlx::Result<Option<(Published, String, String)>> {
    let s: Option<Published> = sqlx::query_as(
        "SELECT user_id, kind, tag, library_id, (SELECT name FROM libraries l WHERE l.id = library_id) AS library_name, include_ratings, include_notes, token FROM publications WHERE token = ?",
    )
    .bind(token)
    .fetch_optional(&state.db)
    .await?;
    let Some(s) = s else { return Ok(None) };
    let owner: Option<(String, String)> =
        sqlx::query_as("SELECT username, display_name FROM users WHERE id = ? AND suspended = 0")
            .bind(&s.user_id)
            .fetch_optional(&state.db)
            .await?;
    Ok(owner.map(|(u, d)| (s, u, d)))
}

#[cfg(test)]
mod tests {
    use crate::app_tests::TestApp;
    use serde_json::json;

    /// Inserts test data written here, nothing from outside.
    async fn sql(app: &TestApp, q: String) {
        sqlx::query(sqlx::AssertSqlSafe(q))
            .execute(&app.state.db)
            .await
            .unwrap();
    }

    /// A book with its latest reading: `finished` on a date, `active` with a
    /// position, or neither.
    async fn add_book(app: &TestApp, uid: &str, id: &str, title: &str, extra: &str) {
        sql(
            app,
            format!(
                "INSERT INTO works (id, title, created_at, seq) VALUES ('w-{id}', '{title}', 0, 0)"
            ),
        )
        .await;
        sql(app, format!("INSERT INTO books (id, user_id, work_id, rank, added_at, seq) VALUES ('{id}', '{uid}', 'w-{id}', 'V', 0, 0)")).await;
        if !extra.is_empty() {
            sql(app, format!("UPDATE books SET {extra} WHERE id = '{id}'")).await;
        }
    }

    async fn reading(
        app: &TestApp,
        uid: &str,
        book: &str,
        finished: Option<&str>,
        pos: i64,
        total: i64,
    ) {
        let f = finished.map_or("NULL".into(), |d| format!("'{d}'"));
        sql(app, format!("INSERT INTO readings (id, book_id, user_id, started_on, finished_on, total, pos, seq) VALUES ('r-{book}', '{book}', '{uid}', '2026-10-01', {f}, {total}, {pos}, 0)")).await;
    }

    async fn publish(app: &TestApp, cookie: &str, body: serde_json::Value) -> String {
        let (status, item) = app.post("/api/publications", body, Some(cookie)).await;
        assert_eq!(status, 200, "{item}");
        item["token"].as_str().unwrap().to_string()
    }

    /// PUB-05: Shelved is the unfinished books not being read; a library is
    /// its books, under its name; leaving the library unpublishes it.
    #[tokio::test]
    async fn shelved_and_a_library() {
        let app = TestApp::new().await;
        let (uid, cookie) = app.user("rri", false).await;
        add_book(&app, &uid, "ba", "Being Read", "active = 1").await;
        reading(&app, &uid, "ba", None, 10, 100).await;
        add_book(&app, &uid, "bs", "Set Aside", "").await;
        reading(&app, &uid, "bs", None, 50, 300).await;
        add_book(&app, &uid, "bn", "Never Begun", "").await;
        add_book(&app, &uid, "bf", "Done With", "").await;
        reading(&app, &uid, "bf", Some("2026-10-20"), 100, 100).await;
        let shelved = publish(
            &app,
            &cookie,
            json!({"kind": "shelved", "include_ratings": false, "include_notes": false}),
        )
        .await;
        let html = get_html(&app, &format!("/s/{shelved}")).await;
        assert!(html.contains("<h1>Shelved</h1>"));
        assert!(html.contains("Set Aside") && html.contains("Never Begun"));
        assert!(!html.contains("Being Read") && !html.contains("Done With"));

        sql(
            &app,
            "INSERT INTO libraries (id, name, created_at, seq) VALUES ('office', 'Office', 0, 0)"
                .into(),
        )
        .await;
        sql(&app, format!("INSERT INTO library_owners (library_id, user_id, added_at) VALUES ('office', '{uid}', 0)")).await;
        sql(&app, "INSERT INTO holdings (id, library_id, work_id, added_at, seq) VALUES ('h1', 'office', 'w-bf', 0, 0)".into()).await;
        // Only one's own libraries.
        let (status, _) = app
            .post(
                "/api/publications",
                json!({"kind": "library", "library_id": "nope", "include_ratings": false, "include_notes": false}),
                Some(&cookie),
            )
            .await;
        assert_eq!(status, 400);
        let office = publish(
            &app,
            &cookie,
            json!({"kind": "library", "library_id": "office", "include_ratings": false, "include_notes": false}),
        )
        .await;
        let html = get_html(&app, &format!("/s/{office}")).await;
        assert!(html.contains("<h1>Office</h1>"));
        assert!(html.contains("Done With") && !html.contains("Set Aside"));
        // Once only.
        let (status, _) = app
            .post(
                "/api/publications",
                json!({"kind": "library", "library_id": "office", "include_ratings": false, "include_notes": false}),
                Some(&cookie),
            )
            .await;
        assert_eq!(status, 409);
        let (status, _) = app
            .post(
                "/api/libraries/office/leave",
                json!({"books": "none"}),
                Some(&cookie),
            )
            .await;
        assert_eq!(status, 200);
        let (status, _) = app.get(&format!("/s/{office}"), None).await;
        assert_eq!(status, 404);
    }

    /// PUB-01
    #[tokio::test]
    async fn profile_lists_published_items_only() {
        let app = TestApp::new().await;
        let (uid, cookie) = app.user("rri", false).await;
        sqlx::query("UPDATE users SET display_name = 'R. Reader', bio = 'Slow reader.'")
            .execute(&app.state.db)
            .await
            .unwrap();
        // Nothing published: the profile looks like an unknown name.
        let html = get_html(&app, "/u/rri").await;
        assert!(html.contains("Nothing here"));
        assert!(!html.contains("Slow reader."));
        assert!(get_html(&app, "/u/nobody").await.contains("Nothing here"));

        add_book(
            &app,
            &uid,
            "b",
            "Piranesi",
            "rating = 4, notes = 'Statues.'",
        )
        .await;
        reading(&app, &uid, "b", Some("2026-10-20"), 245, 245).await;
        let token = publish(
            &app,
            &cookie,
            json!({"kind": "finished", "include_ratings": true, "include_notes": true}),
        )
        .await;
        let html = get_html(&app, "/u/rri").await;
        assert!(html.contains("Slow reader."));
        assert!(html.contains("Piranesi"));
        assert!(html.contains("Read · Oct 2026"));
        // Ratings and notes live on the book's own page, never the profile.
        assert!(!html.contains('★'));
        assert!(!html.contains("Statues."));
        assert!(html.contains(&format!("href=\"/s/{token}/b\"")));
        let page = get_html(&app, &format!("/s/{token}")).await;
        assert!(page.contains("Piranesi"));
        assert!(!page.contains("Slow reader."));
    }

    /// PUB-01, PUB-02: every item is the same gallery, whatever it holds.
    #[tokio::test]
    async fn one_gallery_for_every_item_with_status_on_each_book() {
        let app = TestApp::new().await;
        let (uid, cookie) = app.user("rri", false).await;
        for i in 0..12 {
            add_book(&app, &uid, &format!("b{i}"), &format!("Book {i}"), "").await;
            reading(&app, &uid, &format!("b{i}"), Some("2026-10-20"), 100, 100).await;
        }
        add_book(&app, &uid, "bp", "Percent Book", "active = 1, rank = 'B'").await;
        reading(&app, &uid, "bp", None, 42, 100).await;
        sql(
            &app,
            "UPDATE readings SET unit = 'percent' WHERE id = 'r-bp'".into(),
        )
        .await;
        add_book(&app, &uid, "bq", "Paged Book", "active = 1, rank = 'A'").await;
        reading(&app, &uid, "bq", None, 140, 304).await;
        add_book(&app, &uid, "bz", "Paused Book", "").await;
        reading(&app, &uid, "bz", None, 50, 300).await;
        add_book(&app, &uid, "bn", "New Book", "").await;
        let mut catalog = String::new();
        for kind in ["finished", "active", "catalog"] {
            catalog = publish(
                &app,
                &cookie,
                json!({"kind": kind, "include_ratings": false, "include_notes": kind == "active"}),
            )
            .await;
        }
        let html = get_html(&app, "/u/rri").await;
        // Ten finished covers (two rows of five), marked as cut short, and
        // every section links to its whole list, short or not.
        assert!(html.contains("<ul class=\"shelf cut\""));
        assert!(html.contains("See all 12"));
        assert!(html.contains("See all 2"));
        assert!(html.contains("See all 16"));
        // Currently reading is covers too, in the reader's order, with the
        // progress strip; notes make no difference to the layout.
        assert_eq!(html.matches("<ul class=\"shelf").count(), 3);
        assert!(!html.contains("class=\"reading"));
        let paged = html.find("Currently Reading · page 140 of 304").unwrap();
        let percent = html.find("Currently Reading · 42%").unwrap();
        assert!(paged < percent, "rank A before B");
        assert!(html.contains("<div class=\"strip on\"><span style=\"width:46%\">"));
        // Pages only while reading; the rest say where they stand.
        let all = get_html(&app, &format!("/s/{catalog}")).await;
        assert_eq!(all.matches("Shelved<").count(), 2, "started or not");
        assert!(!all.contains("page 50 of 300"));
        assert!(all.contains("Currently Reading · page 140 of 304"));
        // Strips keep their space on every tile.
        assert_eq!(
            html.matches("class=\"strip").count(),
            html.matches("class=\"bk\"").count()
        );
    }

    /// PUB-04: a book's page always has its status, rating and notes, saying
    /// so when there's nothing to show.
    #[tokio::test]
    async fn a_books_page_shows_rating_and_notes_as_far_as_published() {
        let app = TestApp::new().await;
        let (uid, cookie) = app.user("rri", false).await;
        add_book(
            &app,
            &uid,
            "b",
            "Piranesi",
            "rating = 4, notes = 'The House is kind.\n<b>Tides</b>'",
        )
        .await;
        reading(&app, &uid, "b", Some("2026-10-20"), 245, 245).await;
        add_book(&app, &uid, "u", "Unrated", "").await;
        reading(&app, &uid, "u", Some("2026-09-01"), 10, 10).await;
        let (_, item) = app
            .post(
                "/api/publications",
                json!({"kind": "finished", "include_ratings": false, "include_notes": false}),
                Some(&cookie),
            )
            .await;
        let token = item["token"].as_str().unwrap();
        let id = item["id"].as_str().unwrap();

        // Neither published: both say so; nothing leaks.
        let html = get_html(&app, &format!("/s/{token}/b")).await;
        assert!(html.contains("<h1>Piranesi</h1>"));
        assert!(html.contains("<div class=\"cover\" aria-hidden=\"true\""));
        assert!(html.contains("Read · Oct 2026"));
        assert_eq!(html.matches("<h2>").count(), 3, "status, rating, notes");
        assert_eq!(html.matches("Not published").count(), 2);
        assert!(!html.contains('★'));
        assert!(!html.contains("The House is kind."));
        // The trail leads back to the owner and the item.
        assert!(html.contains("<a href=\"/u/rri\">rri</a>"));
        assert!(html.contains(&format!("<a href=\"/s/{token}\">Read</a>")));
        assert!(html.contains("<span aria-current=\"page\">Piranesi</span>"));

        app.request(
            "PATCH",
            &format!("/api/publications/{id}"),
            Some(json!({"include_ratings": true, "include_notes": true})),
            Some(&cookie),
        )
        .await;
        let html = get_html(&app, &format!("/s/{token}/b")).await;
        assert!(
            html.contains("aria-label=\"4 of 5 stars\">★★★★☆</p>"),
            "{html}"
        );
        // Escaped, line breaks kept by CSS.
        assert!(
            html.contains("<p class=\"note\">The House is kind.\n&lt;b&gt;Tides&lt;/b&gt;</p>")
        );
        assert!(!html.contains("Not published"));
        // Published but empty: said plainly, in the same places.
        let html = get_html(&app, &format!("/s/{token}/u")).await;
        assert!(html.contains("Not rated"));
        assert!(html.contains("No notes"));
        // The item's gallery is unchanged by any of this.
        let gallery = get_html(&app, &format!("/s/{token}")).await;
        assert!(!gallery.contains('★'));
        assert!(!gallery.contains("The House is kind."));

        // Hidden again: gone at once.
        app.request(
            "PATCH",
            &format!("/api/publications/{id}"),
            Some(json!({"include_notes": false})),
            Some(&cookie),
        )
        .await;
        assert!(
            !get_html(&app, &format!("/s/{token}/b"))
                .await
                .contains("The House is kind.")
        );
    }

    /// PUB-03
    #[tokio::test]
    async fn every_public_page_starts_with_the_brand() {
        let app = TestApp::new().await;
        let (uid, cookie) = app.user("rri", false).await;
        add_book(&app, &uid, "b", "Piranesi", "").await;
        reading(&app, &uid, "b", Some("2026-10-20"), 245, 245).await;
        let token = publish(
            &app,
            &cookie,
            json!({"kind": "finished", "include_ratings": false, "include_notes": false}),
        )
        .await;
        for path in [
            "/u/rri".to_string(),
            format!("/s/{token}"),
            format!("/s/{token}/b"),
            "/u/nobody".into(),
        ] {
            let (headers, html) = get_page(&app, &path).await;
            // Never kept stale: what's hidden or unpublished goes at once.
            assert_eq!(headers["cache-control"], "no-cache");
            let brand = html.find("<a class=\"brand\" href=\"/\">").expect("brand");
            assert!(
                brand < html.find("<h1>").unwrap(),
                "{path}: the brand comes first"
            );
            assert!(
                html.contains("src=\"data:image/svg+xml;base64,"),
                "the icon is in the page"
            );
            assert!(!html.contains("Shared from"));
            assert!(html.contains("or is no longer published") == path.contains("nobody"));
        }
    }

    #[test]
    fn bio_markdown_is_safe_and_keeps_line_breaks() {
        let html = super::bio_html(
            "Slow *reader*\nof **long** novels.\n\nSee [my site](https://example.com) or [this](javascript:alert(1)).\n<script>x</script>",
        )
        .into_string();
        assert_eq!(
            html,
            "<p>Slow <em>reader</em><br>of <strong>long</strong> novels.</p>\
             <p>See <a href=\"https://example.com\" rel=\"nofollow ugc noopener\">my site</a> or this.</p><p>&lt;script&gt;x&lt;/script&gt;</p>"
        );
        assert_eq!(
            super::bio_text("Slow *reader*\nof novels.\n\n# Hi"),
            "Slow reader of novels. Hi"
        );
    }

    async fn get_html(app: &TestApp, path: &str) -> String {
        get_page(app, path).await.1
    }

    async fn get_page(app: &TestApp, path: &str) -> (axum::http::HeaderMap, String) {
        use axum::body::Body;
        use axum::http::Request;
        use http_body_util::BodyExt;
        use tower::ServiceExt;
        let res = crate::app::router(app.state.clone())
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let headers = res.headers().clone();
        let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        (headers, String::from_utf8(body).unwrap())
    }
}
