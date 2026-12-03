//! Ctrl+G without a service (D-117, R-T03): the browser opens the site the
//! user chose in Paramètres › En ligne — a translation site that receives
//! the line, or an assistant that receives a translation instruction
//! followed by the line. Nothing is sent by the application itself: the
//! browser opens a page, the user copies the answer back.
//!
//! The address formats of the assistants are not documented by their
//! publishers and may change; an assistant therefore also gets its text in
//! the clipboard, so that a refused address still leaves something to paste.

use crate::tags::{self, TagSet};

/// Beyond this length an address may be too long for an assistant's site:
/// the text goes to the clipboard and the site opens empty (R-T03); for a
/// translation site, the address still carries the text up to
/// [`Site::url_limit`], the clipboard holding it too.
pub const MAX_URL: usize = 2000;

/// The sites Ctrl+G can open (`[Online] BrowserSite`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Site {
    /// Google Translate, as in 0.3.1.
    #[default]
    Google,
    Deepl,
    Chatgpt,
    Claude,
    Perplexity,
}

impl Site {
    pub const ALL: [Site; 5] = [
        Site::Google,
        Site::Deepl,
        Site::Chatgpt,
        Site::Claude,
        Site::Perplexity,
    ];

    /// The value of `[Online] BrowserSite`.
    pub fn id(self) -> &'static str {
        match self {
            Site::Google => "google",
            Site::Deepl => "deepl",
            Site::Chatgpt => "chatgpt",
            Site::Claude => "claude",
            Site::Perplexity => "perplexity",
        }
    }

    /// The site of a configuration value; Google for an unknown one.
    pub fn from_id(s: &str) -> Site {
        Site::ALL
            .into_iter()
            .find(|x| x.id().eq_ignore_ascii_case(s.trim()))
            .unwrap_or_default()
    }

    /// The message key of its name in the list.
    pub fn i18n_key(self) -> &'static str {
        match self {
            Site::Google => "browser-site-google",
            Site::Deepl => "browser-site-deepl",
            Site::Chatgpt => "browser-site-chatgpt",
            Site::Claude => "browser-site-claude",
            Site::Perplexity => "browser-site-perplexity",
        }
    }

    /// The longest text the site's free page translates at once, beyond
    /// which the text goes in parts cut at a line break or a sentence:
    /// Google Traduction 5 000 characters (it cuts a longer text itself, in
    /// the middle of a word: « kilome|ter », commanditaire, 2 décembre
    /// 2026), DeepL 1 500. None for an assistant.
    pub fn page_limit(self) -> Option<usize> {
        match self {
            Site::Google => Some(5000),
            Site::Deepl => Some(1500),
            _ => None,
        }
    }

    /// The longest address that carries the text: a translation site
    /// takes a long address (Google Traduction writes the text in its own
    /// address); beyond, the page opens empty and the text is pasted.
    pub fn url_limit(self) -> usize {
        match self {
            Site::Google | Site::Deepl => 12_000,
            _ => MAX_URL,
        }
    }

    /// An assistant receives an instruction, a translation site the line.
    pub fn is_assistant(self) -> bool {
        matches!(self, Site::Chatgpt | Site::Claude | Site::Perplexity)
    }

    /// The address with `text`, the languages in ISO 639-1 (`src` empty:
    /// detected by the site).
    fn url_with(self, text: &str, src: &str, dst: &str) -> String {
        let enc = encode(text);
        match self {
            Site::Google => format!(
                "https://translate.google.com/?sl={}&tl={dst}&text={enc}&op=translate",
                or_auto(src)
            ),
            // DeepL reads the text in the fragment, a slash written « \/ ».
            Site::Deepl => format!(
                "https://www.deepl.com/translator#{}/{dst}/{}",
                or_auto(src),
                enc.replace("%2F", "%5C%2F")
            ),
            Site::Chatgpt => format!("https://chatgpt.com/?q={enc}"),
            Site::Claude => format!("https://claude.ai/new?q={enc}"),
            Site::Perplexity => format!("https://www.perplexity.ai/search?q={enc}"),
        }
    }

    /// The page without text, where the user pastes.
    fn home(self, src: &str, dst: &str) -> String {
        match self {
            Site::Google => format!(
                "https://translate.google.com/?sl={}&tl={dst}&op=translate",
                or_auto(src)
            ),
            Site::Deepl => format!("https://www.deepl.com/translator#{}/{dst}/", or_auto(src)),
            Site::Chatgpt => "https://chatgpt.com/".into(),
            Site::Claude => "https://claude.ai/new".into(),
            Site::Perplexity => "https://www.perplexity.ai/".into(),
        }
    }
}

fn or_auto(src: &str) -> &str {
    if src.trim().is_empty() { "auto" } else { src }
}

/// Percent-encoding of everything but the unreserved characters.
pub fn encode(text: &str) -> String {
    let mut enc = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                enc.push(b as char)
            }
            _ => enc.push_str(&format!("%{b:02X}")),
        }
    }
    enc
}

/// What the languages and the game of the line are.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// ISO 639-1, empty when unknown.
    pub src: String,
    pub dst: String,
    /// The game's name, for the instruction.
    pub game: String,
    /// The tags to list in the instruction: every `<…>` of a plugin line
    /// (`<mag>`, `<dur>`, `<1>` are not among the game's checked tags, but
    /// an assistant must copy them all), the placeholders of a text file.
    pub tags: TagSet,
}

/// What Ctrl+G does: the address to open, the text to put in the
/// clipboard, and whether the page opens without it (a line too long).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    pub url: String,
    pub clipboard: Option<String>,
    pub too_long: bool,
    /// A text longer than the site translates at once: this part (from 1)
    /// and the number of parts, the clipboard holding this part only.
    pub part: Option<(usize, usize)>,
}

/// The opening of `line` on `site` (R-T03).
pub fn opening(site: Site, line: &str, cx: &Context) -> Opening {
    opening_part(site, line, cx, 0)
}

/// [`opening`] for the part `part` (from 0) of a text longer than the site
/// translates at once; `part` is ignored for a shorter text.
pub fn opening_part(site: Site, line: &str, cx: &Context, part: usize) -> Opening {
    let text = if site.is_assistant() {
        instruction(line, cx)
    } else {
        line.to_string()
    };
    if let Some(max) = site.page_limit()
        && text.chars().count() > max
    {
        let ps = parts(&text, max);
        let k = part.min(ps.len() - 1);
        // The part in the address when it fits, and in the clipboard.
        let url = site.url_with(&ps[k], &cx.src, &cx.dst);
        let fits = url.len() <= site.url_limit();
        return Opening {
            url: if fits {
                url
            } else {
                site.home(&cx.src, &cx.dst)
            },
            clipboard: Some(ps[k].clone()),
            too_long: !fits,
            part: Some((k + 1, ps.len())),
        };
    }
    let url = site.url_with(&text, &cx.src, &cx.dst);
    if url.len() > site.url_limit() {
        return Opening {
            url: site.home(&cx.src, &cx.dst),
            clipboard: Some(text),
            too_long: true,
            part: None,
        };
    }
    if url.len() > MAX_URL {
        // A long address: the text also in the clipboard, in case.
        return Opening {
            url,
            clipboard: Some(text),
            too_long: false,
            part: None,
        };
    }
    Opening {
        url,
        // An assistant's address may be refused: the text stays at hand.
        clipboard: site.is_assistant().then_some(text),
        too_long: false,
        part: None,
    }
}

/// `text` in parts of at most `max` characters, cut after the last line
/// break before the limit, else after the end of a sentence, else after a
/// space, else at the limit; never inside a tag `<…>`. Put end to end, the
/// parts give the text back.
pub fn parts(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut out = Vec::new();
    let mut rest = text;
    while rest.chars().count() > max {
        // Byte offset of the character `max` (the end of the window).
        let window_end = rest.char_indices().nth(max).map_or(rest.len(), |(i, _)| i);
        let window = &rest[..window_end];
        // The tags open at the end of the window are not cut.
        let safe = |i: usize| -> bool {
            let before = &window[..i];
            before.rfind('<').is_none_or(|o| before[o..].contains('>'))
        };
        let pick = |pat: &dyn Fn(char, Option<char>) -> bool| -> Option<usize> {
            let cs: Vec<(usize, char)> = window.char_indices().collect();
            (0..cs.len()).rev().find_map(|k| {
                let (i, c) = cs[k];
                let next = cs.get(k + 1).map(|x| x.1);
                let cut = i + c.len_utf8();
                (cut > 0 && cut < window.len() + 1 && pat(c, next) && safe(cut)).then_some(cut)
            })
        };
        let cut = pick(&|c, _| c == '\n')
            .filter(|&i| i > window.len() / 3)
            .or_else(|| {
                pick(&|c, n| {
                    matches!(c, '.' | '!' | '?' | '。' | '！' | '？')
                        && n.is_none_or(char::is_whitespace)
                })
                .filter(|&i| i > window.len() / 3)
            })
            .or_else(|| pick(&|c, _| c == ' ').filter(|&i| i > window.len() / 3))
            .unwrap_or(window_end);
        let cut = if cut == 0 { window_end } else { cut };
        out.push(rest[..cut].to_string());
        rest = &rest[cut..];
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// The instruction an assistant receives, followed by the line: the rules
/// of the profiles' prompt (D-03) for one text — languages, the line's tags
/// and numbers to copy, line breaks to keep, the answer alone. In English,
/// like the profiles: every model reads it.
pub fn instruction(line: &str, cx: &Context) -> String {
    let lang = |iso1: &str| {
        if iso1.trim().is_empty() {
            "its language".to_string()
        } else {
            super::profile::lang_name(iso1)
        }
    };
    let mut s = String::new();
    s.push_str("You are a professional translator of video game texts");
    if !cx.game.trim().is_empty() {
        s.push_str(&format!(" ({})", cx.game.trim()));
    }
    s.push_str(".\n");
    s.push_str(&format!(
        "Translate the text below from {} to {}.\nRules:\n",
        lang(&cx.src),
        lang(&cx.dst)
    ));
    s.push_str(
        "- Answer with the translation only: no commentary, no quotation marks, no code fence.\n",
    );
    let mut found: Vec<String> = Vec::new();
    for t in tags::tags(line, &cx.tags) {
        if !found.contains(&t.text) {
            found.push(t.text);
        }
    }
    if !found.is_empty() {
        s.push_str(&format!(
            "- Copy these tags exactly, never translate, remove or add one: {}.\n",
            found.join(" ")
        ));
    }
    let mut numbers: Vec<String> = Vec::new();
    for n in tags::numbers(line, &cx.tags) {
        if !numbers.contains(&n.text) {
            numbers.push(n.text);
        }
    }
    if !numbers.is_empty() {
        s.push_str(&format!("- Keep these numbers: {}.\n", numbers.join(", ")));
    }
    if line.contains('\n') {
        s.push_str("- Keep every line break where it is.\n");
    }
    s.push_str(
        "- Keep the tone, the register and the punctuation of the original; keep proper nouns.\n",
    );
    s.push_str("\nText:\n");
    s.push_str(line);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx() -> Context {
        Context {
            src: "en".into(),
            dst: "fr".into(),
            game: "The Elder Scrolls V: Skyrim Special Edition".into(),
            tags: TagSet::any(),
        }
    }

    #[test]
    fn each_site_opens_with_the_line_and_the_languages() {
        let line = "Iron Sword / <mag> points";
        let g = opening(Site::Google, line, &cx());
        assert!(
            g.url
                .starts_with("https://translate.google.com/?sl=en&tl=fr&text=Iron%20Sword")
        );
        assert_eq!(g.clipboard, None);
        let d = opening(Site::Deepl, line, &cx());
        assert!(
            d.url
                .starts_with("https://www.deepl.com/translator#en/fr/Iron%20Sword%20%5C%2F")
        );
        for (site, base) in [
            (Site::Chatgpt, "https://chatgpt.com/?q="),
            (Site::Claude, "https://claude.ai/new?q="),
            (Site::Perplexity, "https://www.perplexity.ai/search?q="),
        ] {
            let o = opening(site, line, &cx());
            assert!(o.url.starts_with(base), "{}", o.url);
            assert!(!o.too_long);
            // The instruction with the line, also in the clipboard.
            let text = o.clipboard.unwrap();
            assert!(text.contains("from English to French"), "{text}");
            assert!(text.ends_with(line));
            assert!(o.url.contains(&encode("from English to French")));
        }
        // No source language: detected by the site.
        let c = Context {
            src: String::new(),
            ..cx()
        };
        assert!(opening(Site::Google, "x", &c).url.contains("sl=auto&tl=fr"));
    }

    #[test]
    fn a_long_line_goes_through_the_clipboard() {
        // Too long for an assistant's address, short enough for every page.
        let line = "a b ".repeat(300);
        for site in Site::ALL {
            let o = opening(site, &line, &cx());
            assert!(o.clipboard.as_deref().unwrap().ends_with(&line), "{site:?}");
            if site.is_assistant() {
                assert!(o.too_long, "{site:?}");
                assert!(o.url.len() < 100, "{}", o.url);
            } else {
                // A translation site still receives it in its address.
                assert!(!o.too_long, "{site:?}");
                assert!(o.url.contains(&encode(&line)), "{site:?}");
            }
        }
        // Beyond the address of a translation site (4 000 ideographs, nine
        // bytes each once encoded): the page opens empty.
        let zh = "龙".repeat(4000);
        let o = opening(Site::Google, &zh, &cx());
        assert!(o.too_long && o.url.len() < 100);
        assert_eq!(o.clipboard.as_deref(), Some(zh.as_str()));
    }

    #[test]
    fn a_text_longer_than_the_page_goes_in_parts() {
        // A book of 9 245 characters (RFM.esm, recette du 30 novembre 2026).
        let para = "The Order of the Knights is hereby established. <Alias=Player> shall venture forth to slay highwaymen.\n";
        let book: String = para.repeat(90);
        assert!(book.chars().count() > 9000);
        // Google Traduction: two parts, cut at a line break, each in the
        // address and in the clipboard.
        let g = opening(Site::Google, &book, &cx());
        assert_eq!(g.part, Some((1, 2)));
        assert!(!g.too_long);
        let mut glued = String::new();
        for k in 0..2 {
            let p = opening_part(Site::Google, &book, &cx(), k);
            let text = p.clipboard.unwrap();
            assert!(text.chars().count() <= 5000);
            assert!(k == 1 || text.ends_with('\n'));
            assert!(p.url.contains(&encode(&text)), "{k}");
            glued.push_str(&text);
        }
        assert_eq!(glued, book);
        // DeepL: parts of 1 500 characters at most.
        let o = opening(Site::Deepl, &book, &cx());
        let (first, n) = o.part.unwrap();
        assert_eq!(first, 1);
        assert!(n >= 7, "{n}");
        assert!(o.url.starts_with("https://www.deepl.com/translator#en/fr/"));
        let mut glued = String::new();
        for k in 0..n {
            let p = opening_part(Site::Deepl, &book, &cx(), k);
            assert_eq!(p.part, Some((k + 1, n)));
            let text = p.clipboard.unwrap();
            assert!(text.chars().count() <= 1500);
            // Cut at a line break.
            assert!(k + 1 == n || text.ends_with('\n'), "{k}");
            glued.push_str(&text);
        }
        assert_eq!(glued, book);
        // An assistant takes it whole.
        assert_eq!(opening(Site::Claude, &book, &cx()).part, None);
        // A part beyond the last: the last.
        assert_eq!(
            opening_part(Site::Deepl, &book, &cx(), 99).part,
            Some((n, n))
        );
        // A short text: one opening, no parts.
        assert_eq!(opening(Site::Deepl, "Iron Sword", &cx()).part, None);
    }

    #[test]
    fn the_parts_give_the_text_back() {
        let s = "One. Two words here! <Alias=Some Long Name> three four five six.";
        for max in [1, 3, 7, 10, 16, 25, 200] {
            let ps = parts(s, max);
            assert_eq!(ps.concat(), s, "{max}");
            assert!(ps.iter().all(|p| p.chars().count() <= max), "{max} {ps:?}");
        }
        // A tag is not cut when a space before it allows.
        let ps = parts(s, 30);
        assert!(
            ps.iter()
                .all(|p| p.matches('<').count() == p.matches('>').count()),
            "{ps:?}"
        );
        // Sentences first when there is no line break.
        assert_eq!(parts("Aaa bbb. Ccc ddd eee.", 12)[0], "Aaa bbb.");
        // Characters beyond ASCII.
        let fr = "Épée à deux mains — forgée à Blancherive. ".repeat(10);
        assert_eq!(parts(&fr, 50).concat(), fr);
        assert_eq!(parts("", 10), vec![String::new()]);
    }

    #[test]
    fn the_instruction_lists_the_tags_and_numbers_of_the_line() {
        let text = instruction(
            "Deals <mag> damage for 10 seconds.\nMax. <1> times, 25%.",
            &cx(),
        );
        assert!(text.contains("tags exactly"), "{text}");
        assert!(text.contains("<mag>") && text.contains("<1>"), "{text}");
        assert!(text.contains("Keep these numbers: 10"), "{text}");
        assert!(text.contains("line break"), "{text}");
        assert!(text.contains("Skyrim Special Edition"));
        let plain = instruction("Iron Sword", &cx());
        assert!(!plain.contains("tags exactly"));
        assert!(!plain.contains("numbers"));
    }

    #[test]
    fn the_whole_text_is_encoded() {
        // (The test of the Google address of 0.3.1, kept.)
        assert_eq!(
            encode("Salt & Pepper #2\nA/B é"),
            "Salt%20%26%20Pepper%20%232%0AA%2FB%20%C3%A9"
        );
    }

    #[test]
    fn the_setting_reads_back() {
        for s in Site::ALL {
            assert_eq!(Site::from_id(s.id()), s);
        }
        assert_eq!(Site::from_id("unknown"), Site::Google);
        assert_eq!(Site::from_id(" Claude "), Site::Claude);
    }
}
