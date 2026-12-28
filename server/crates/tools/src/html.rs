//! Turns a web page into plain text a model can read, with its headings, lists, links and code.

/// Never shown, or never part of what the page is about.
const SKIPPED: &[&str] = &["script", "style", "noscript", "svg", "template", "iframe", "nav", "footer", "form", "button", "select", "canvas", "head", "title"];
const BLOCKS: &[&str] = &["p", "div", "section", "article", "main", "header", "aside", "tr", "table", "ul", "ol", "dl", "dt", "dd", "blockquote", "figure", "figcaption", "details", "summary", "hr", "br"];

pub fn text(html: &str, base: Option<&url::Url>) -> String {
    let mut out = String::new();
    let (mut skip, mut code) = (0usize, 0usize);
    let mut links: Vec<(usize, String)> = vec![];
    let mut rest = html;
    let mut skipped_by: Vec<String> = vec![];
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else { words(&mut out, rest, skip, code); break };
        words(&mut out, &rest[..at], skip, code);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
            continue;
        }
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            words(&mut out, "<", skip, code);
            rest = &rest[1..];
            continue;
        }
        let end = tag_end(rest);
        let tag = &rest[1..end];
        rest = rest.get(end + 1..).unwrap_or("");
        let closes = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
        if SKIPPED.contains(&name.as_str()) {
            if closes {
                if let Some(at) = skipped_by.iter().rposition(|each| *each == name) {
                    skipped_by.truncate(at);
                    skip = skipped_by.len();
                }
            } else if !tag.ends_with('/') {
                if matches!(name.as_str(), "script" | "style") {
                    // What is inside is not HTML.
                    let close = format!("</{name}");
                    rest = rest.to_ascii_lowercase().find(&close).map_or("", |at| &rest[at..]);
                    rest = rest.find('>').map_or("", |at| &rest[at + 1..]);
                    continue;
                }
                skipped_by.push(name);
                skip = skipped_by.len();
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        match (name.as_str(), closes) {
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => { gap(&mut out, 2); out.push_str(&"#".repeat(name[1..].parse().unwrap_or(1))); out.push(' ') }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => gap(&mut out, 2),
            ("li", false) => { gap(&mut out, 1); out.push_str("- ") }
            ("pre", false) => { gap(&mut out, 2); out.push_str("```\n"); code += 1 }
            ("pre", true) if code > 0 => { gap(&mut out, 1); out.push_str("```\n\n"); code -= 1 }
            ("code", _) if code == 0 => out.push('`'),
            ("td" | "th", true) => out.push_str(" | "),
            ("a", false) => {
                let to = attribute(tag, "href").filter(|to| !to.starts_with('#') && !to.starts_with("javascript:")).and_then(|to| match base { Some(base) => base.join(&to).ok().map(String::from), None => Some(to) });
                links.push((out.len(), to.unwrap_or_default()));
            }
            ("a", true) => {
                if let Some((from, to)) = links.pop() {
                    let shown = out.get(from..).unwrap_or("").trim().to_string();
                    if !shown.is_empty() && !to.is_empty() && !shown.contains('\n') && from <= out.len() {
                        out.truncate(from);
                        out.push_str(&format!("[{shown}]({to})"));
                    }
                }
            }
            ("img", _) => {
                if let Some(alt) = attribute(tag, "alt").filter(|alt| alt.len() > 2) {
                    out.push_str(&format!("[picture: {alt}]"));
                }
            }
            (name, _) if BLOCKS.contains(&name) => gap(&mut out, if name == "p" { 2 } else { 1 }),
            _ => {}
        }
    }
    // At most one empty line in a row.
    let mut lines: Vec<&str> = vec![];
    for line in out.lines().map(str::trim_end) {
        if !(line.is_empty() && lines.last().is_none_or(|last| last.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().into()
}

pub fn title(html: &str) -> Option<String> {
    let low = html.to_ascii_lowercase();
    let from = low.find("<title")? + low[low.find("<title")?..].find('>')? + 1;
    let to = from + low[from..].find("</title")?;
    let title = decode(html.get(from..to)?);
    Some(title.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|title| !title.is_empty())
}

fn tag_end(text: &str) -> usize {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '>') => return at,
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), c) if open == c => quote = None,
            _ => {}
        }
        if at > 20_000 {
            break;
        }
    }
    text.find('>').unwrap_or(text.len() - 1).max(1)
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let at = low.find(&format!(" {name}="))? + name.len() + 2;
    let rest = tag.get(at..)?;
    let value = match rest.chars().next()? {
        quote @ ('"' | '\'') => rest[1..].split(quote).next()?,
        _ => rest.split(|c: char| c.is_whitespace()).next()?,
    };
    Some(decode(value))
}

fn gap(out: &mut String, lines: usize) {
    while out.ends_with(' ') {
        out.pop();
    }
    let have = out.len() - out.trim_end_matches('\n').len();
    if !out.is_empty() {
        out.push_str(&"\n".repeat(lines.saturating_sub(have)));
    }
}

fn words(out: &mut String, text: &str, skip: usize, code: usize) {
    if skip > 0 || text.is_empty() {
        return;
    }
    let text = decode(text);
    if code > 0 {
        out.push_str(&text);
        return;
    }
    if text.starts_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
    out.push_str(&text.split_whitespace().collect::<Vec<_>>().join(" "));
    if text.ends_with(char::is_whitespace) && !out.ends_with(char::is_whitespace) && !out.is_empty() {
        out.push(' ');
    }
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(at, _)| at);
        let known = end.and_then(|end| {
            let name = &rest[1..end];
            Some((end, match name {
                "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', "nbsp" => ' ', "ndash" => '–', "mdash" => '—', "hellip" => '…', "rsquo" => '’', "lsquo" => '‘', "rdquo" => '”', "ldquo" => '“', "copy" => '©', "middot" => '·', "bull" => '•', "rarr" => '→', "larr" => '←', "times" => '×',
                _ => char::from_u32(name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")).map(|hex| u32::from_str_radix(hex, 16)).or_else(|| name.strip_prefix('#').map(str::parse))?.ok()?)?,
            }))
        });
        match known {
            Some((end, c)) => { out.push(c); rest = &rest[end + 1..] }
            None => { out.push('&'); rest = &rest[1..] }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_becomes_text() {
        let page = "<html><head><title>A &amp; B</title><style>x{}</style></head><body><nav><a href='/'>Home</a></nav><h1>Hello <b>you</b></h1><p>One\n two <a href=\"/b?x=1\">link</a>.</p><script>if (a<b) {}</script><ul><li>first</li><li>second &#8594; x</li></ul><pre><code>a\n  b &lt; c</code></pre>5 < 6<table><tr><td>1</td><td>2</td></tr></table></body>";
        let base = url::Url::parse("https://x.y/a/").unwrap();
        let text = text(page, Some(&base));
        assert_eq!(text, "# Hello you\n\nOne two [link](https://x.y/b?x=1).\n\n- first\n- second → x\n\n```\na\n  b < c\n```\n\n5 < 6\n1 | 2 |");
        assert_eq!(title(page).as_deref(), Some("A & B"));
    }

    #[test]
    fn broken_pages_do_not_break_it() {
        for page in ["<", "<a", "<a href=\"", "<script>", "</", "<p>é<", "&", "&#xZZ;", "<!--", "<a href='x'>é</a></a></pre>", "<svg><path/></svg>ok"] {
            text(page, None);
        }
        assert_eq!(text("<svg><path/></svg>ok", None), "ok");
    }
}
