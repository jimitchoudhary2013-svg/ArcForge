//! Valve's text format: `"key" "value"` pairs and nested `"key" { … }` blocks.

/// Steam writes the same key with different capitals over the years, so
/// lookups ignore case.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Block(Vec<(String, Node)>);

#[derive(Debug, PartialEq, Eq)]
enum Node {
    Text(String),
    Block(Block),
}

impl Block {
    /// Reads as much as makes sense. A file cut short keeps what came before.
    pub fn parse(source: &str) -> Self {
        Self::read(&mut Tokens(source.trim_start_matches('\u{feff}')))
    }

    fn read(tokens: &mut Tokens) -> Self {
        let mut entries = Vec::new();
        while let Some(token) = tokens.next() {
            let key = match token {
                Token::Text(key) => key,
                Token::Close => break,
                Token::Open => continue,
            };
            match tokens.next() {
                Some(Token::Text(value)) => entries.push((key, Node::Text(value))),
                Some(Token::Open) => entries.push((key, Node::Block(Self::read(tokens)))),
                Some(Token::Close) | None => break,
            }
        }
        Block(entries)
    }

    fn get(&self, key: &str) -> Option<&Node> {
        self.0
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, node)| node)
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Node::Text(text) => Some(text),
            Node::Block(_) => None,
        }
    }

    pub fn number(&self, key: &str) -> Option<i64> {
        self.text(key)?.trim().parse().ok()
    }

    pub fn block(&self, key: &str) -> Option<&Block> {
        match self.get(key)? {
            Node::Block(block) => Some(block),
            Node::Text(_) => None,
        }
    }

    /// Follows a chain of nested blocks.
    pub fn at(&self, path: &[&str]) -> Option<&Block> {
        path.iter().try_fold(self, |block, key| block.block(key))
    }

    pub fn blocks(&self) -> impl Iterator<Item = (&str, &Block)> {
        self.0.iter().filter_map(|(key, node)| match node {
            Node::Block(block) => Some((key.as_str(), block)),
            Node::Text(_) => None,
        })
    }

    pub fn texts(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().filter_map(|(key, node)| match node {
            Node::Text(text) => Some((key.as_str(), text.as_str())),
            Node::Block(_) => None,
        })
    }
}

enum Token {
    Text(String),
    Open,
    Close,
}

struct Tokens<'a>(&'a str);

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            self.0 = self.0.trim_start();
            match self.0.strip_prefix("//") {
                Some(rest) => self.0 = rest.split_once('\n').map_or("", |(_, next)| next),
                None => break,
            }
        }
        let mut chars = self.0.char_indices();
        let (_, first) = chars.next()?;
        match first {
            '{' => {
                self.0 = &self.0[1..];
                Some(Token::Open)
            }
            '}' => {
                self.0 = &self.0[1..];
                Some(Token::Close)
            }
            '"' => {
                let mut text = String::new();
                while let Some((at, ch)) = chars.next() {
                    match ch {
                        '"' => {
                            self.0 = &self.0[at + 1..];
                            return Some(Token::Text(text));
                        }
                        '\\' => match chars.next() {
                            Some((_, 'n')) => text.push('\n'),
                            Some((_, 't')) => text.push('\t'),
                            Some((_, escaped)) => text.push(escaped),
                            None => break,
                        },
                        _ => text.push(ch),
                    }
                }
                // No closing quote: the file was cut short.
                self.0 = "";
                None
            }
            _ => {
                let end = self
                    .0
                    .find(|ch: char| ch.is_whitespace() || matches!(ch, '{' | '}' | '"'))
                    .unwrap_or(self.0.len());
                let (word, rest) = self.0.split_at(end);
                self.0 = rest;
                Some(Token::Text(word.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_blocks_and_escapes_are_read() {
        let block = Block::parse(
            r#"
            // a comment
            "LibraryFolders"
            {
                "0" { "path" "D:\\Steam Library" "apps" { "730" "123" } }
                "contentstatsid" "-42"
            }"#,
        );
        let folders = block.block("libraryfolders").unwrap();
        assert_eq!(folders.number("ContentStatsID"), Some(-42));
        let first = folders.blocks().next().unwrap();
        assert_eq!(first.0, "0");
        assert_eq!(first.1.text("path"), Some(r"D:\Steam Library"));
        assert_eq!(folders.at(&["0", "apps"]).unwrap().text("730"), Some("123"));
    }

    #[test]
    fn a_file_cut_short_keeps_what_came_before() {
        let block = Block::parse(r#""AppState" { "appid" "10" "name" "Half-L"#);
        assert_eq!(block.at(&["appstate"]).unwrap().text("appid"), Some("10"));
        assert_eq!(Block::parse("\u{0}\u{0}\u{0}").texts().count(), 0);
        assert_eq!(Block::parse(""), Block::default());
        assert_eq!(Block::parse("}}}}{{{{"), Block::default());
    }
}
