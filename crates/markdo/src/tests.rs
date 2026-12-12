//! The renderer's tests: what reaches the HTML and what doesn't.

use crate::{Part, Renderer, Resolved, Resolver, embed::EMBED_MARK, render::DEFAULT_MAX_EMBEDS, split_embeds, to_html};

/// An application with pages (`app:page/N`), its own pictures
/// (`/pictures/N`) and a wiki.
struct App {
    /// Whether its links have been looked up yet.
    looked_up: bool,
}

const PLAN: &str = "app:page/1";
const GONE: &str = "app:page/2";
const UNKNOWN: &str = "app:page/3";

impl Resolver for App {
    fn resolve(&self, url: &str) -> Option<Resolved> {
        if !url.starts_with("app:") {
            return None;
        }
        if !self.looked_up {
            return Some(Resolved::Pending { fallback: "…".into() });
        }
        Some(match url {
            PLAN => Resolved::Link { href: r#"/pages/1?x="y""#.into(), title: "Plan <b>A</b>".into() },
            GONE => Resolved::Unavailable { fallback: "No longer visible".into(), hint: Some("Moved".into()) },
            _ => Resolved::Pending { fallback: "…".into() },
        })
    }

    fn embeddable(&self, _url: &str) -> bool {
        self.looked_up
    }

    fn wiki_link(&self, target: &str) -> Option<String> {
        match target.to_lowercase().as_str() {
            "setup" => Some("/w/s/1".into()),
            "rules" => Some("/w/s/2".into()),
            _ => None,
        }
    }

    fn allows_image(&self, url: &str) -> bool {
        url.strip_prefix("/pictures/").is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
    }
}

const APP: App = App { looked_up: true };

fn app() -> Renderer<'static> {
    Renderer::new().resolver(&APP)
}

fn wiki() -> Renderer<'static> {
    app().wiki_links(true).heading_ids(true)
}

#[test]
fn renders_the_usual_things() {
    let html = to_html("# Plan\n\n- [x] **bold** and ~~old~~\n\n| a | b |\n|---|---|\n| 1 | 2 |");
    assert!(html.contains("<h1>Plan</h1>"));
    assert!(html.contains("<strong>bold</strong>"));
    assert!(html.contains("<del>old</del>"));
    assert!(html.contains("<table>"));
    assert!(html.contains("checkbox"));
}

#[test]
fn raw_html_shows_as_text() {
    let html = to_html("hi <script>alert(1)</script>\n\n<img src=x onerror=alert(1)>");
    assert!(!html.contains("<script"));
    assert!(!html.contains("<img"));
    assert!(html.contains("&lt;script&gt;"));
}

#[test]
fn line_breaks_are_the_only_html_let_through() {
    let html = to_html("| a |\n| --- |\n| one<br>two<BR/>three<br />four |");
    assert!(html.contains("one<br>two<br>three<br>four"), "{html}");
    let html = to_html("x <br onclick=\"a()\"> <b>y</b> <br><script>");
    assert!(html.contains("&lt;br onclick"), "{html}");
    assert!(html.contains("&lt;b&gt;y&lt;/b&gt;"), "{html}");
    assert!(html.contains("<br>&lt;script&gt;"), "{html}");
}

#[test]
fn only_safe_links_and_images_survive() {
    assert!(to_html("[ok](https://example.com)").contains(r#"href="https://example.com""#));
    assert!(to_html("[ok](/boards)").contains(r#"href="/boards""#));
    assert!(to_html("[ok](notes/today)").contains(r#"href="notes/today""#));
    assert!(to_html("[mail](mailto:a@b.c)").contains(r#"href="mailto:a@b.c""#));
    assert!(to_html("[x](javascript:alert(1))").contains(r##"href="#""##));
    assert!(to_html("[x](JaVaScript:alert(1))").contains(r##"href="#""##));
    assert!(to_html("[x](data:text/html,hi)").contains(r##"href="#""##));
    assert!(to_html("![x](https://example.com/a.png)").contains(r#"src="https://example.com/a.png""#));
    assert!(to_html("![x](http://example.com/a.png)").contains(r#"src="""#));
    // Unclaimed, an application's own scheme goes nowhere.
    assert!(to_html("[x](app:page/1)").contains(r##"href="#""##));
}

#[test]
fn pictures_from_the_site_only_where_the_resolver_allows() {
    assert!(app().to_html("![x](/pictures/7)").contains(r#"src="/pictures/7""#));
    assert!(!to_html("![x](/pictures/7)").contains("pictures"));
    assert!(!app().to_html("![x](/pictures/../signout)").contains("signout"));
    assert!(!app().to_html("![x](/account/avatar)").contains("avatar"));
}

#[test]
fn pictures_can_be_named_by_their_file_alone() {
    let source = "![Bucket: files, Key: users/123/photo.jpg, Size: 4.2 MB](https://x.io/p.jpg \"users/123/photo.jpg\")";
    let html = Renderer::new().clean_picture_alt(true).to_html(source);
    assert!(html.contains(r#"alt="photo.jpg · 4.2 MB""#), "{html}");
    assert!(html.contains(r#"title="photo.jpg""#), "{html}");
    assert!(!html.contains("users/123"), "{html}");
    // Off by default.
    assert!(to_html(source).contains("users/123"));
    // A description with no file in it stays.
    let html = Renderer::new().clean_picture_alt(true).to_html("![A *chart* of sales](https://x.io/a.png)");
    assert!(html.contains(r#"alt="A chart of sales""#), "{html}");
}

#[test]
fn a_picture_given_its_size_keeps_its_place() {
    let html = to_html("![photo.jpg|800x600](https://example.com/p.jpg \"a <b>\")");
    assert!(
        html.contains(
            r#"<img src="https://example.com/p.jpg" alt="photo.jpg" title="a &lt;b&gt;" width="800" height="600">"#
        ),
        "{html}"
    );
    let unsafe_one = to_html("![x|8x6](javascript:alert(1))");
    assert!(!unsafe_one.contains("javascript") && !unsafe_one.contains("width"), "{unsafe_one}");
}

#[test]
fn tables_with_widths_get_their_columns() {
    let html = to_html("| a | b |\n| :------ | ------------ |\n| 1 | 2 |");
    assert!(html.contains(r#"<table><colgroup><col style="width:6ch"><col style="width:12ch"></colgroup>"#), "{html}");
    // Plain or even dashes: no widths.
    assert!(!to_html("| a | b |\n| --- | --- |").contains("colgroup"));
    assert!(!to_html("| a | b |\n|------|------|").contains("colgroup"));
    let html = wiki().to_html("| a | b |\n| ---- | -------- |");
    assert!(html.contains(r#"<col style="width:8ch">"#), "{html}");
}

#[test]
fn table_checkboxes_render_as_boxes() {
    let html = to_html("| Book | Read |\n| --- | --- |\n| A | [x] |\n| B | [ ] |\n| C | [x] later |");
    assert!(html.contains(r#"<input type="checkbox" class="md-check" checked disabled>"#), "{html}");
    assert!(html.contains(r#"<input type="checkbox" class="md-check" disabled>"#), "{html}");
    // Anything more in the cell keeps it text.
    assert!(html.contains("[x] later"), "{html}");
    // Outside tables, brackets are brackets.
    assert!(to_html("[x] alone").contains("[x] alone"));
    assert!(wiki().to_html("| R |\n| --- |\n| [X] |").contains("checked disabled"));
}

#[test]
fn equations_render_inline_and_on_their_own() {
    let html = to_html("Area $\\pi r^2$, and:\n\n$$\n\\sum_i x_i\n$$\n\nCosts $5 and $6.");
    assert!(html.contains(r#"<span class="md-math" data-tex="\pi r^2">"#), "{html}");
    assert!(html.contains(r#"<span class="md-math md-math-block""#), "{html}");
    // Prices aren't equations.
    assert!(html.contains("Costs $5 and $6."), "{html}");
    // Nor is anything in code.
    assert!(to_html("`$x$`").contains("<code>$x$</code>"));
    assert!(wiki().to_html("$x$ and [[Setup]]").contains("md-math"));
}

#[cfg(feature = "mathml")]
#[test]
fn equations_are_mathml_with_the_feature() {
    let html = to_html("$x$\n\n$$y$$");
    assert!(html.contains(r#"<math display="inline">"#), "{html}");
    assert!(html.contains(r#"<math display="block">"#), "{html}");
}

#[test]
fn hard_breaks_keep_each_line() {
    let lines = Renderer::new().hard_breaks(true);
    assert_eq!(lines.to_html("Load balancer\nport 443"), "<p>Load balancer<br />\nport 443</p>\n");
    assert_eq!(to_html("one\ntwo"), "<p>one\ntwo</p>\n");
}

#[test]
fn bare_addresses_become_links_when_asked() {
    let auto = Renderer::new().autolink(true);
    let html = auto.to_html("see https://github.com/a/b. and `https://a.io`");
    assert!(html.contains(r#"<a href="https://github.com/a/b">https://github.com/a/b</a>."#), "{html}");
    assert!(html.contains("<code>https://a.io</code>"), "{html}");
    // Not in code blocks, and not twice in a link.
    assert!(!auto.to_html("```\nhttps://a.io\n```").contains("<a "));
    let linked = auto.to_html("[docs https://docs.rs](https://docs.rs/x)");
    assert_eq!(linked.matches("<a ").count(), 1, "{linked}");
    assert!(!to_html("https://a.io").contains("<a "));
}

#[test]
fn wiki_links_go_to_their_pages() {
    let html = wiki().to_html("See [[Setup]] and [[ rules |the rules]].");
    assert!(html.contains(r#"<a href="/w/s/1">Setup</a>"#), "{html}");
    assert!(html.contains(r#"<a href="/w/s/2">the rules</a>"#), "{html}");
    // Off unless asked.
    assert!(app().to_html("[[Setup]]").contains("[[Setup]]"));
}

#[test]
fn missing_wiki_links_are_marked_and_escaped() {
    let html = wiki().to_html("[[<b>Gone</b>|<i>x</i>]]");
    assert!(html.contains(r#"<span class="md-wiki-missing">&lt;i&gt;x&lt;/i&gt;</span>"#), "{html}");
    assert!(!html.contains("<b>") && !html.contains("<i>"), "{html}");
    let html = wiki().to_html(r#"[[a" onmouseover="x]]"#);
    assert!(!html.contains(r#"" onmouseover"#), "{html}");
    // Without a resolver every page is missing.
    assert!(Renderer::new().wiki_links(true).to_html("[[Setup]]").contains("md-wiki-missing"));
}

#[test]
fn wiki_links_stay_text_in_code_and_other_links() {
    let html = wiki().to_html("`[[Setup]]`\n\n```\n[[Setup]]\n```\n\n[see [[Setup]]](https://example.com)");
    assert!(!html.contains("/w/s/1"), "{html}");
    assert_eq!(html.matches("[[Setup]]").count(), 3, "{html}");
}

#[test]
fn wiki_rendering_is_as_safe_as_the_rest() {
    let html = wiki().to_html("hi <script>alert(1)</script> [[Setup]]\n\n[x](javascript:alert(1))");
    assert!(!html.contains("<script"));
    assert!(html.contains(r##"href="#""##));
    assert!(html.contains(r#"href="/w/s/1""#));
}

#[test]
fn headings_get_their_anchors_when_asked() {
    let html = wiki().to_html("# Getting started\n\n## Install `ant`\n\n## Getting started");
    assert!(html.contains(r#"<h1 id="h-getting-started">"#), "{html}");
    assert!(html.contains(r#"<h2 id="h-install-ant">"#), "{html}");
    assert!(html.contains(r#"<h2 id="h-getting-started-2">"#), "{html}");
    assert!(to_html("# Plain").contains("<h1>Plain</h1>"));
}

#[test]
fn claimed_links_show_their_title_and_go_to_it() {
    let html = app().to_html(&format!("[]({PLAN}) and [our plan]({PLAN})"));
    assert!(
        html.contains(r#"<a class="md-resolved" href="/pages/1?x=&quot;y&quot;">Plan &lt;b&gt;A&lt;/b&gt;</a>"#),
        "{html}"
    );
    assert!(html.contains(r#"<a class="md-resolved" href="/pages/1?x=&quot;y&quot;">our plan</a>"#), "{html}");
    assert!(!html.contains("app:"), "{html}");
}

#[test]
fn claimed_links_to_whats_gone_say_so() {
    let html = app().to_html(&format!("[]({GONE}) and [the map]({GONE})"));
    assert!(html.contains(r#"<span class="md-unavailable" title="Moved">No longer visible</span>"#), "{html}");
    // The link's own words are the writer's, so they stay.
    assert!(html.contains(r#"title="Moved">the map</span>"#), "{html}");
    assert!(!html.contains("<a") && !html.contains("app:"), "{html}");
}

#[test]
fn claimed_links_not_looked_up_wait() {
    let html = app().to_html(&format!("[]({UNKNOWN}) and [the deck]({UNKNOWN})"));
    assert!(html.contains(r#"<span class="md-pending">…</span>"#), "{html}");
    assert!(html.contains(r#"<span class="md-pending">the deck</span>"#), "{html}");
    assert!(!html.contains("app:"));
}

#[test]
fn resolved_hrefs_still_need_a_safe_scheme() {
    struct Bad;
    impl Resolver for Bad {
        fn resolve(&self, _url: &str) -> Option<Resolved> {
            Some(Resolved::Link { href: "javascript:alert(1)".into(), title: "x".into() })
        }
    }
    let html = Renderer::new().resolver(&Bad).to_html("[a](app:1)");
    assert!(!html.contains("javascript"), "{html}");
}

#[test]
fn a_picture_inside_a_claimed_link_keeps_the_link_whole() {
    let html = app().to_html(&format!("[![logo](https://x.io/l.png)]({PLAN}) after"));
    assert!(html.contains(r#"<a class="md-resolved""#), "{html}");
    assert!(html.contains(r#"<img src="https://x.io/l.png" alt="logo" /></a> after"#), "{html}");
}

#[test]
fn claimed_links_work_in_wikis() {
    let html = wiki().to_html(&format!("[see [[Setup]]]({PLAN}) and [[Setup]]"));
    // The words inside a link aren't made a link again.
    assert_eq!(html.matches("<a ").count(), 2, "{html}");
    assert!(html.contains(r#"class="md-resolved""#) && html.contains(r#"href="/w/s/1""#), "{html}");
}

#[test]
fn embeds_on_their_own_line_show_in_place() {
    let html = app().to_html(&format!("Before.\n\n![]({PLAN})\n\nAfter."));
    assert_eq!(
        split_embeds(&html),
        [Part::Html("<p>Before.</p>\n"), Part::Embed(PLAN.into()), Part::Html("<p>After.</p>\n")],
        "{html}"
    );
    // Alone, with nothing around it.
    assert_eq!(split_embeds(&app().to_html(&format!("![]({GONE})"))), [Part::Embed(GONE.into())]);
}

#[test]
fn embeds_anywhere_else_are_links() {
    for source in [format!("See ![]({PLAN}) here."), format!("> ![]({PLAN})"), format!("- ![]({PLAN})")] {
        let html = app().to_html(&source);
        assert!(!html.contains(EMBED_MARK), "{html}");
        assert!(html.contains(r#"class="md-resolved""#), "{html}");
    }
    // Not embeddable: a link.
    let html = Renderer::new().resolver(&App { looked_up: false }).to_html(&format!("![]({PLAN})"));
    assert!(!html.contains(EMBED_MARK) && html.contains("md-pending"), "{html}");
    // Past the most a document shows in place.
    let many: Vec<String> = (0..DEFAULT_MAX_EMBEDS + 2).map(|_| format!("![]({PLAN})")).collect();
    let html = app().to_html(&many.join("\n\n"));
    assert_eq!(html.matches(EMBED_MARK).count(), DEFAULT_MAX_EMBEDS);
    assert_eq!(html.matches(r#"class="md-resolved""#).count(), 2);
    assert!(!app().max_embeds(0).to_html(&format!("![]({PLAN})")).contains(EMBED_MARK));
}

#[test]
fn embed_marks_cant_be_forged() {
    let html = app().to_html(&format!("{EMBED_MARK}{PLAN}-->\n\n`{EMBED_MARK}x-->`"));
    assert_eq!(split_embeds(&html).len(), 1, "{html}");
}

#[test]
fn embed_addresses_cant_end_their_marker() {
    struct Any;
    impl Resolver for Any {
        fn resolve(&self, _url: &str) -> Option<Resolved> {
            Some(Resolved::Pending { fallback: String::new() })
        }
        fn embeddable(&self, _url: &str) -> bool {
            true
        }
    }
    let html = Renderer::new().resolver(&Any).to_html("![](a-->b)");
    assert_eq!(split_embeds(&html), [Part::Embed("a-->b".into())], "{html}");
}

#[test]
fn pieces_render_as_a_page_does_without_their_paragraph() {
    let math = Renderer::new().piece_html("$x^2$");
    assert!(math.starts_with(r#"<span class="md-math""#) && !math.contains("<p>"), "{math}");
    let picture = Renderer::new().piece_html("![A cat](https://example.com/cat.png)");
    assert!(picture.starts_with("<img") && picture.contains(r#"alt="A cat""#), "{picture}");
    assert!(!Renderer::new().piece_html("![x](javascript:alert(1))").contains("javascript"));
    // An embed is a link here.
    let embed = app().piece_html(&format!("![]({PLAN})"));
    assert!(embed.starts_with(r#"<a class="md-resolved""#) && !embed.contains("<!--"), "{embed}");
}

#[test]
fn events_can_be_changed_before_writing() {
    use pulldown_cmark::{Event, html};
    let events: Vec<Event<'_>> = Renderer::new()
        .events("hi <b>")
        .into_iter()
        .map(|event| match event {
            Event::Text(text) => Event::Text(text.to_uppercase().into()),
            other => other,
        })
        .collect();
    let mut out = String::new();
    html::push_html(&mut out, events.into_iter());
    assert_eq!(out, "<p>HI &lt;B&gt;</p>\n");
}
