//! Stores describe games in HTML. The window never sees any of it: this turns
//! it into plain text.

/// Paragraphs and list items become lines, everything else in tags goes.
pub fn to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('>') else {
            // A "<" that never closes is cut-off markup, not text.
            rest = "";
            break;
        };
        let tag = rest[at + 1..at + end].to_ascii_lowercase();
        let closing = tag.starts_with('/');
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        rest = &rest[at + end + 1..];
        match name.as_str() {
            "br" | "p" | "li" | "ul" | "ol" | "div" | "h1" | "h2" | "h3" | "tr" => out.push('\n'),
            // What is between these is code, not something to read.
            "script" | "style" if !closing => {
                let close = format!("</{name}");
                rest = rest
                    .to_ascii_lowercase()
                    .find(&close)
                    .map_or("", |at| &rest[at..]);
            }
            _ => {}
        }
    }
    out.push_str(rest);
    let decoded = decode(&out);
    let mut lines: Vec<String> = decoded
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    lines.dedup_by(|a, b| a.is_empty() && b.is_empty());
    lines.join("\n").trim().to_string()
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, ch)| *ch == ';');
        let known = end.and_then(|(end, _)| Some((end, entity(&rest[1..end])?)));
        match known {
            Some((end, ch)) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code).filter(|ch| !ch.is_control());
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" | "rsquo" => '\'',
        "nbsp" => ' ',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "bull" => '\u{2022}',
        "reg" => '\u{ae}',
        "trade" => '\u{2122}',
        "copy" => '\u{a9}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_becomes_plain_lines() {
        assert_eq!(
            to_text("<p>Run &amp; jump.</p><ul><li>Big   caves</li><li>&quot;Boss&quot; &#39;fights&#39;</li></ul>"),
            "Run & jump.\n\nBig caves\n\n\"Boss\" 'fights'"
        );
        assert_eq!(
            to_text("AT&T; R&D 5 &unknown; x"),
            "AT&T; R&D 5 &unknown; x"
        );
    }

    #[test]
    fn code_never_gets_through() {
        assert_eq!(to_text("a<script>alert(1)</script>b"), "ab");
        assert_eq!(to_text("a<img src=x onerror=alert(1)>b"), "ab");
        // Written as entities it is only text, and the window shows it as text.
        assert_eq!(to_text("&lt;script&gt;"), "<script>");
        assert_eq!(to_text("cut off <a href="), "cut off");
    }
}
