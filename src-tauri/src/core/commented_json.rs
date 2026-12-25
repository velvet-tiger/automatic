//! JSON with comments, as Cursor's `mcp.json` and Deno's config allow it.

use serde_json::Value;

/// Parse JSON that may hold `//` and `/* */` comments and a comma after the
/// last item. Pure.
pub fn parse(text: &str) -> serde_json::Result<Value> {
    let mut json = String::with_capacity(text.len());
    // Where a comma in `json` stands that may turn out to be the last one.
    let mut comma = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            // Cursor ends the comment at either character. Reading on past a
            // carriage return would hide a server in its settings from the
            // trust prompt.
            ('/', Some('/')) => while chars.next_if(|c| !matches!(c, '\n' | '\r')).is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut before = ' ';
                // A comment that never ends takes the rest, and the text
                // then fails to parse unless it was complete.
                while let Some(c) = chars.next().filter(|c| !(before == '*' && *c == '/')) {
                    before = c;
                }
                json.push(' ');
            }
            ('"', _) => {
                comma = None;
                json.push(c);
                while let Some(c) = chars.next() {
                    json.push(c);
                    match c {
                        '\\' => json.extend(chars.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => {
                if let (']' | '}', Some(at)) = (c, comma) {
                    json.replace_range(at..at + 1, " ");
                }
                if !c.is_whitespace() {
                    comma = (c == ',').then_some(json.len());
                }
                json.push(c);
            }
        }
    }
    serde_json::from_str(&json)
}
