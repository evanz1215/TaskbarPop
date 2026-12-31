//! 讀寫 JSON。自己寫是因為要保留屬性的順序與數字原本的寫法、允許註解與結尾逗號，並回報錯誤在第幾個字。

use std::fmt::Write;

/// 和 .NET 版相同的巢狀上限。
const MAX_DEPTH: usize = 64;

/// parse_wrapped 最多讀幾個值，物件、陣列與最外層本身也各算一個。每個值都占記憶體，太多時還沒檢查完就會用掉好幾 GB。
const MAX_WRAPPED_VALUES: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// 原本的寫法。
    Number(String),
    String(Text),
    Array(Vec<Value>),
    Object(Vec<(Text, Value)>),
}

/// 字串；None 是語法合法、但是有 "\ud800" 這種不成對的跳脫字元。
pub type Text = Option<String>;

/// 錯誤在哪一行的哪一個字，都從 1 起算。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub line: usize,
    pub column: usize,
}

/// parse_wrapped 讀不成的原因。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrappedError {
    Syntax(SyntaxError),
    TooManyValues,
}

impl Value {
    pub fn text(text: impl Into<String>) -> Self {
        Value::String(Some(text.into()))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(Some(text)) => Some(text),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Value>> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// 不分大小寫找屬性；重複時用最後一個。不是物件時回 None。
    pub fn get(&self, name: &str) -> Option<&Value> {
        let Value::Object(members) = self else { return None };
        members.iter().rev().find(|(key, _)| is_name(key, name)).map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        let Value::Object(members) = self else { return None };
        members.iter_mut().rev().find(|(key, _)| is_name(key, name)).map(|(_, value)| value)
    }

    /// 已經有的屬性在原位改值，沒有的加在最後。
    pub fn set(&mut self, name: &str, value: Value) {
        if let Some(existing) = self.get_mut(name) {
            *existing = value;
        } else if let Value::Object(members) = self {
            members.push((Some(name.to_string()), value));
        }
    }

    pub fn remove(&mut self, name: &str) {
        if let Value::Object(members) = self {
            members.retain(|(key, _)| !is_name(key, name));
        }
    }

    /// 有沒有不成對的跳脫字元，有的話寫不回去。
    pub fn has_broken_text(&self) -> bool {
        match self {
            Value::String(text) => text.is_none(),
            Value::Array(items) => items.iter().any(Value::has_broken_text),
            Value::Object(members) => members.iter().any(|(key, value)| key.is_none() || value.has_broken_text()),
            _ => false,
        }
    }

    pub fn to_compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, None);
        out
    }

    /// 每層縮排兩格，換行是 \n，結尾沒有換行。
    pub fn to_pretty(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, Some(0));
        out
    }

    fn write(&self, out: &mut String, indent: Option<usize>) {
        match self {
            Value::Null => out.push_str("null"),
            Value::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Value::Number(raw) => out.push_str(raw),
            Value::String(text) => write_string(out, text.as_deref().unwrap_or("")),
            Value::Array(items) => write_list(out, indent, ('[', ']'), items, |out, item, inner| item.write(out, inner)),
            Value::Object(members) => write_list(out, indent, ('{', '}'), members, |out, (key, value), inner| {
                write_string(out, key.as_deref().unwrap_or(""));
                out.push_str(if inner.is_some() { ": " } else { ":" });
                value.write(out, inner);
            }),
        }
    }
}

fn is_name(key: &Text, name: &str) -> bool {
    key.as_deref().is_some_and(|key| same_text(key, name))
}

/// 兩段文字 same_text 時結果相同，可以當 HashSet 與 HashMap 的鍵。
pub fn folded(text: &str) -> String {
    text.chars().flat_map(char::to_uppercase).collect()
}

/// 不分大小寫比對，包含英文以外的字母。
pub fn same_text(a: &str, b: &str) -> bool {
    a == b || a.chars().flat_map(char::to_uppercase).eq(b.chars().flat_map(char::to_uppercase))
}

fn write_list<T>(
    out: &mut String,
    indent: Option<usize>,
    (open, close): (char, char),
    items: &[T],
    each: impl Fn(&mut String, &T, Option<usize>),
) {
    out.push(open);
    let inner = indent.map(|depth| depth + 1);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        new_line(out, inner);
        each(out, item, inner);
    }
    if !items.is_empty() {
        new_line(out, indent);
    }
    out.push(close);
}

fn new_line(out: &mut String, indent: Option<usize>) {
    if let Some(depth) = indent {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    }
}

pub fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if c.is_control() => write!(out, "\\u{:04X}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// 照標準的 JSON 讀。
pub fn parse(text: &str) -> Result<Value, SyntaxError> {
    Parser::new(text, false).document()
}

/// 另外允許註解與結尾逗號。
pub fn parse_lenient(text: &str) -> Result<Value, SyntaxError> {
    Parser::new(text, true).document()
}

/// 和 parse_lenient 相同，但是多允許一層：把別的 JSON 檔整個放在裡面的檔案用，裡面那一份才能和自己單獨一個檔時一樣深。
/// 檔案可能是別人給的，所以值太多時不讀。
pub fn parse_wrapped(text: &str) -> Result<Value, WrappedError> {
    let mut parser = Parser { max_depth: MAX_DEPTH + 1, max_values: MAX_WRAPPED_VALUES, ..Parser::new(text, true) };
    let result = parser.document();
    result.map_err(|error| if parser.values > parser.max_values { WrappedError::TooManyValues } else { WrappedError::Syntax(error) })
}

/// 物件的屬性名稱與值原本的寫法，重複的名稱留在第一次的位置、用最後一次的值；不是物件或名稱有問題時回 None。
pub fn raw_members(text: &str) -> Option<Vec<(String, String)>> {
    let mut parser = Parser::new(text, false);
    let mut members: Vec<(String, String)> = Vec::new();
    parser.skip().ok()?;
    if parser.peek() != Some(b'{') {
        return None;
    }
    let mut broken = false;
    parser
        .members(1, |parser, key, depth| {
            let start = parser.at;
            parser.value(depth)?;
            let raw = parser.text[start..parser.at].to_string();
            match key {
                None => broken = true,
                Some(key) => match members.iter_mut().find(|(name, _)| *name == key) {
                    Some(existing) => existing.1 = raw,
                    None => members.push((key, raw)),
                },
            }
            Ok(())
        })
        .ok()?;
    parser.end().ok()?;
    (!broken).then_some(members)
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    lenient: bool,
    max_depth: usize,
    max_values: usize,
    /// 讀到第幾個值。
    values: usize,
}

/// 出錯的位置，是位元組的索引。
struct Fault(usize);

type Parsed<T> = Result<T, Fault>;

impl<'a> Parser<'a> {
    fn new(text: &'a str, lenient: bool) -> Self {
        Self { text, bytes: text.as_bytes(), at: 0, lenient, max_depth: MAX_DEPTH, max_values: usize::MAX, values: 0 }
    }

    fn document(&mut self) -> Result<Value, SyntaxError> {
        let result = self.skip().and_then(|_| self.value(0)).and_then(|value| self.end().map(|_| value));
        result.map_err(|Fault(at)| {
            let before = &self.bytes[..at.min(self.bytes.len())];
            let start = before.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            SyntaxError {
                line: before.iter().filter(|&&b| b == b'\n').count() + 1,
                column: before[start..].iter().filter(|&&b| b & 0xC0 != 0x80).count() + 1,
            }
        })
    }

    fn end(&mut self) -> Parsed<()> {
        self.skip()?;
        if self.at < self.bytes.len() { Err(Fault(self.at)) } else { Ok(()) }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// 跳過空白，允許時也跳過註解。
    fn skip(&mut self) -> Parsed<()> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.at += 1,
                Some(b'/') if self.lenient => {
                    let rest = &self.text[self.at..];
                    if rest.starts_with("//") {
                        self.at += rest.find('\n').unwrap_or(rest.len());
                    } else if rest.starts_with("/*") {
                        let end = rest[2..].find("*/").ok_or(Fault(self.bytes.len()))?;
                        self.at += end + 4;
                    } else {
                        return Err(Fault(self.at));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn value(&mut self, depth: usize) -> Parsed<Value> {
        let start = self.at;
        self.values += 1;
        if self.values > self.max_values {
            return Err(Fault(start));
        }
        match self.peek() {
            Some(b'{') => {
                let mut members = Vec::new();
                self.members(depth + 1, |parser, key, depth| {
                    members.push((key, parser.value(depth)?));
                    Ok(())
                })?;
                Ok(Value::Object(members))
            }
            Some(b'[') => {
                let mut items = Vec::new();
                self.list(b']', depth + 1, |parser, depth| {
                    items.push(parser.value(depth)?);
                    Ok(())
                })?;
                Ok(Value::Array(items))
            }
            Some(b'"') => Ok(Value::String(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                for (word, value) in [("true", Value::Bool(true)), ("false", Value::Bool(false)), ("null", Value::Null)] {
                    if self.text[start..].starts_with(word) {
                        self.at += word.len();
                        return Ok(value);
                    }
                }
                Err(Fault(start))
            }
        }
    }

    fn members(&mut self, depth: usize, mut each: impl FnMut(&mut Self, Text, usize) -> Parsed<()>) -> Parsed<()> {
        self.list(b'}', depth, |parser, depth| {
            if parser.peek() != Some(b'"') {
                return Err(Fault(parser.at));
            }
            let key = parser.string()?;
            parser.skip()?;
            if parser.peek() != Some(b':') {
                return Err(Fault(parser.at));
            }
            parser.at += 1;
            parser.skip()?;
            each(parser, key, depth)
        })
    }

    fn list(&mut self, close: u8, depth: usize, mut each: impl FnMut(&mut Self, usize) -> Parsed<()>) -> Parsed<()> {
        if depth > self.max_depth {
            return Err(Fault(self.at));
        }
        self.at += 1;
        self.skip()?;
        if self.peek() == Some(close) {
            self.at += 1;
            return Ok(());
        }
        loop {
            each(self, depth)?;
            self.skip()?;
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(c) if c == close => {
                    self.at += 1;
                    return Ok(());
                }
                _ => return Err(Fault(self.at)),
            }
            self.skip()?;
            if self.lenient && self.peek() == Some(close) {
                self.at += 1;
                return Ok(());
            }
        }
    }

    fn number(&mut self) -> Parsed<Value> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        if self.peek() == Some(b'0') {
            self.at += 1;
        } else {
            self.digits()?;
        }
        if self.peek() == Some(b'.') {
            self.at += 1;
            self.digits()?;
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.at += 1;
            if let Some(b'+' | b'-') = self.peek() {
                self.at += 1;
            }
            self.digits()?;
        }
        Ok(Value::Number(self.text[start..self.at].to_string()))
    }

    fn digits(&mut self) -> Parsed<()> {
        let start = self.at;
        while let Some(b'0'..=b'9') = self.peek() {
            self.at += 1;
        }
        if self.at == start { Err(Fault(start)) } else { Ok(()) }
    }

    fn string(&mut self) -> Parsed<Text> {
        self.at += 1;
        let mut text = String::new();
        let mut broken = false;
        loop {
            let run = self.at;
            while self.peek().is_some_and(|b| b >= 0x20 && b != b'"' && b != b'\\') {
                self.at += 1;
            }
            text.push_str(&self.text[run..self.at]);
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok((!broken).then_some(text));
                }
                Some(b'\\') => {
                    self.at += 1;
                    match self.escape()? {
                        Some(c) => text.push(c),
                        None => broken = true,
                    }
                }
                _ => return Err(Fault(self.at)),
            }
        }
    }

    /// 反斜線後面的部分；不成對的代理字元回 None。
    fn escape(&mut self) -> Parsed<Option<char>> {
        let kind = self.peek().ok_or(Fault(self.at))?;
        self.at += 1;
        Ok(Some(match kind {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex()?;
                if !(0xD800..0xDC00).contains(&first) || !self.text[self.at..].starts_with("\\u") {
                    return Ok(char::from_u32(first));
                }
                let back = self.at;
                self.at += 2;
                let second = self.hex()?;
                if !(0xDC00..0xE000).contains(&second) {
                    self.at = back;
                    return Ok(None);
                }
                return Ok(char::from_u32(0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)));
            }
            _ => return Err(Fault(self.at - 1)),
        }))
    }

    fn hex(&mut self) -> Parsed<u32> {
        let mut value = 0;
        for _ in 0..4 {
            let digit = self.peek().and_then(|b| (b as char).to_digit(16)).ok_or(Fault(self.at))?;
            value = value * 16 + digit;
            self.at += 1;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_number_text_and_characters() {
        let text = r#"{"b":1.50,"a":[true,null,"\u3000😀\n\""],"e":{},"f":[]}"#;
        let value = parse(text).unwrap();

        assert_eq!(value.to_compact(), "{\"b\":1.50,\"a\":[true,null,\"\u{3000}😀\\n\\\"\"],\"e\":{},\"f\":[]}");
        assert_eq!(
            value.to_pretty(),
            "{\n  \"b\": 1.50,\n  \"a\": [\n    true,\n    null,\n    \"\u{3000}😀\\n\\\"\"\n  ],\n  \"e\": {},\n  \"f\": []\n}"
        );
    }

    #[test]
    fn comments_and_trailing_commas_are_only_for_lenient() {
        let text = "/* a */ [1, // b\n 2,]";
        assert_eq!(parse_lenient(text).unwrap().to_compact(), "[1,2]");
        assert!(parse(text).is_err());
        assert!(parse("[1,]").is_err());
        assert!(parse_lenient("[,]").is_err());
    }

    #[test]
    fn surrogates_must_come_in_pairs() {
        assert_eq!(parse(r#""\ud83d\ude00""#).unwrap(), Value::text("😀"));
        for text in [r#""\ud800""#, r#""\ude00""#, r#""\ud800\u0041""#] {
            assert_eq!(parse(text).unwrap(), Value::String(None), "{text}");
        }
    }

    #[test]
    fn malformed_text_is_rejected() {
        for text in ["01", "-", "1.", "1e", "tru", "\"a", "\"\u{1}\"", "\"\\x\"", "\"\\u12\"", "{\"a\"}", "{1:2}", "1 2", "[1 2]"] {
            assert!(parse(text).is_err(), "{text}");
        }
        assert!(parse(&"[".repeat(100_000)).is_err());
        assert!(parse(&format!("{}{}", "[".repeat(64), "]".repeat(64))).is_ok());
        assert!(parse(&format!("{}{}", "[".repeat(65), "]".repeat(65))).is_err());
        assert!(parse_wrapped(&format!("{}{}", "[".repeat(65), "]".repeat(65))).is_ok());
        assert!(parse_wrapped(&format!("{}{}", "[".repeat(66), "]".repeat(66))).is_err());
    }

    #[test]
    fn names_ignore_case_and_the_last_one_wins() {
        let mut value = parse(r#"{"Name":1,"x":2,"NAME":3}"#).unwrap();
        assert_eq!(value.get("name"), Some(&Value::Number("3".into())));
        value.remove("name");
        value.set("X", Value::Null);
        assert_eq!(value.to_compact(), r#"{"x":null}"#);
    }

    #[test]
    fn folded_text_is_equal_exactly_when_the_text_is_the_same() {
        for (a, b, same) in [("Name", "nAME", true), ("É", "é", true), ("ß", "SS", true), ("a", "b", false), ("a", "a ", false)] {
            assert_eq!((folded(a) == folded(b), same_text(a, b)), (same, same), "{a} {b}");
        }
    }

    #[test]
    fn raw_members_keep_the_original_text() {
        let members = raw_members(r#" { "a": { "x":  1 }, "b": 2.0, "a": "\u0041" } "#).unwrap();
        assert_eq!(members, [("a".into(), r#""\u0041""#.into()), ("b".into(), "2.0".into())]);
        for text in ["[]", "{", "{} x", r#"{"\ud800":1}"#] {
            assert_eq!(raw_members(text), None, "{text}");
        }
    }
}
