//! `:` emoji search over the `emojis` crate (CLDR names + gemoji shortcodes).

use emojis::EmojiVersion;
use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};

pub const MAX_RESULTS: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub struct EmojiHit {
    pub glyph: &'static str,
    pub name: String,
    pub indices: Vec<u32>,
}

fn all() -> impl Iterator<Item = &'static emojis::Emoji> {
    // skin-tone variants are reachable through their base emoji only
    emojis::iter().filter(|e| e.skin_tone().is_none_or(|t| t == emojis::SkinTone::Default))
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn hit(e: &'static emojis::Emoji, indices: Vec<u32>) -> EmojiHit {
    EmojiHit {
        glyph: e.as_str(),
        name: capitalise(e.name()),
        indices,
    }
}

/// The newest Emoji version the installed emoji font has, or `None` when there is no such font (then
/// nothing is known and everything is offered). The `emojis` crate follows Unicode, the font comes
/// a release behind: the lighthouse of Emoji 18 against a font with Emoji 17 is a box with a number
/// in it. Shapes about one emoji per version, so ask once.
pub fn newest_drawn(cx: &gpui::App) -> Option<EmojiVersion> {
    let text = gpui::WindowTextSystem::new(cx.text_system().clone());
    let font = gpui::font(ashd_ui::theme(cx).font_sans.clone());
    newest_with(&mut |emoji| {
        let run = gpui::TextRun {
            len: emoji.len(),
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = text.layout_line(emoji, gpui::px(17.), &[run], None);
        // one glyph, and out of the emoji font: a sequence the font does not know falls apart
        // into several, a character it does not know comes from another font
        let glyphs: Vec<_> = line.runs.iter().flat_map(|r| &r.glyphs).collect();
        matches!(glyphs[..], [g] if g.is_emoji)
    })
}

/// The newest version of which `draws` can draw anything.
fn newest_with(draws: &mut dyn FnMut(&'static str) -> bool) -> Option<EmojiVersion> {
    let mut versions: Vec<EmojiVersion> = all().map(|e| e.emoji_version()).collect();
    versions.sort();
    versions.dedup();
    versions.into_iter().rev().find(|v| all().any(|e| e.emoji_version() == *v && draws(e.as_str())))
}

/// Empty query: the first smileys (`recent` glyphs first). Otherwise fuzzy over name and shortcodes.
/// An emoji newer than `newest` (see [`newest_drawn`]) has no glyph and is not offered.
pub fn search(
    query: &str,
    matcher: &mut Matcher,
    recent: &[String],
    newest: Option<EmojiVersion>,
) -> Vec<EmojiHit> {
    let drawn = |e: &emojis::Emoji| newest.is_none_or(|v| e.emoji_version() <= v);
    let q = query.trim();
    if q.is_empty() {
        let mut out: Vec<EmojiHit> = recent.iter().filter_map(|g| emojis::get(g)).map(|e| hit(e, Vec::new())).collect();
        for e in emojis::Group::SmileysAndEmotion.emojis() {
            if out.len() >= MAX_RESULTS {
                break;
            }
            if e.skin_tone().is_none_or(|t| t == emojis::SkinTone::Default) && !out.iter().any(|h| h.glyph == e.as_str()) && drawn(e) {
                out.push(hit(e, Vec::new()));
            }
        }
        return out;
    }
    let pattern = Pattern::parse(q, CaseMatching::Ignore, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, &'static emojis::Emoji)> = Vec::new();
    for e in all().filter(|e| drawn(e)) {
        let mut hay = e.name().to_string();
        for s in e.shortcodes() {
            hay.push(' ');
            hay.push_str(s);
        }
        if let Some(s) = pattern.score(Utf32Str::new(&hay, &mut buf), matcher) {
            scored.push((s, e));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name().len().cmp(&b.1.name().len())));
    // drop loose subsequence matches far behind the best hit
    let best = scored.first().map(|s| s.0).unwrap_or(0);
    scored.retain(|s| s.0 * 2 >= best);
    scored.truncate(MAX_RESULTS);
    let mut idx = Vec::new();
    scored
        .into_iter()
        .map(|(_, e)| {
            idx.clear();
            let name = capitalise(e.name());
            let mut indices = Vec::new();
            if pattern.indices(Utf32Str::new(&name, &mut buf), matcher, &mut idx).is_some() {
                idx.sort_unstable();
                idx.dedup();
                indices = idx.clone();
            }
            hit(e, indices)
        })
        .collect()
}

pub fn matcher() -> Matcher {
    Matcher::new(Config::DEFAULT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_name_and_shortcode() {
        let mut m = matcher();
        let hits = search("rocket", &mut m, &[], None);
        assert_eq!(hits[0].glyph, "🚀");
        assert_eq!(hits[0].name, "Rocket");
        assert!(hits.len() < 12, "loose matches are dropped: {}", hits.len());
        assert_eq!(hits[0].indices, [0, 1, 2, 3, 4, 5]);
        let hits = search("thumbsup", &mut m, &[], None);
        assert!(hits.iter().any(|h| h.glyph == "👍"));
        assert!(search("qzxqzxqzx", &mut m, &[], None).is_empty());
    }

    #[test]
    fn empty_query_shows_recent_then_smileys() {
        let mut m = matcher();
        let hits = search("", &mut m, &["🚀".to_string()], None);
        assert_eq!(hits[0].glyph, "🚀");
        assert_eq!(hits.len(), MAX_RESULTS);
        assert!(hits.iter().skip(1).all(|h| h.glyph != "🚀"));
    }

    /// Tester T2: the lighthouse was a box with "01F6D9" in it.
    #[test]
    fn an_emoji_newer_than_the_font_is_not_offered() {
        let mut m = matcher();
        let version = |g: &str| emojis::get(g).expect("known").emoji_version();
        // a font with everything but the newest emoji, one of which is the lighthouse
        let newest = newest_with(&mut |g| version(g) < version("🛙"));
        assert!(newest.is_some_and(|v| v < version("🛙") && v >= version("💡")));
        let mut has = |g: &str, newest| search("light", &mut m, &[], newest).iter().any(|h| h.glyph == g);
        assert!(has("🛙", None) && has("💡", None));
        assert!(!has("🛙", newest) && has("💡", newest));
        assert_eq!(newest_with(&mut |_| false), None, "no emoji font: nothing is known, nothing is left out");
        assert_eq!(search("", &mut m, &[], newest).len(), MAX_RESULTS);
    }
}
