//! 句子的寫法是 vue-i18n 訊息語法的子集：{name}、@:{'key'}、{'文字'} 與分開單複數的 " | "。

use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;

use crate::json::{self, Value};

pub type Argument<'a> = (&'a str, &'a dyn Display);

/// 句子的一段：照樣顯示的文字、要代入的參數名稱，或引用的 key。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Text(&'a str),
    Argument(&'a str),
    Reference(&'a str),
}

pub struct Messages {
    json: &'static str,
    fallback: Option<&'static Messages>,
    zero_is_singular: bool,
    sentences: OnceLock<HashMap<String, String>>,
}

impl Messages {
    pub const fn new(json: &'static str, fallback: Option<&'static Messages>, zero_is_singular: bool) -> Self {
        Self { json, fallback, zero_is_singular, sentences: OnceLock::new() }
    }

    /// 第一次要用句子時才讀。檔案有錯時留空，改用另一種語言；測試會先擋下。
    pub fn sentences(&self) -> &HashMap<String, String> {
        self.sentences.get_or_init(|| match json::parse(self.json) {
            Ok(Value::Object(members)) => {
                members.into_iter().filter_map(|(key, value)| Some((key?, value.as_str()?.to_string()))).collect()
            }
            _ => HashMap::new(),
        })
    }

    /// 代入參數後的句子。找不到時用另一種語言，都沒有就回 key；寫錯的句子照原文回傳。
    pub fn say(&self, key: &str, arguments: &[Argument], count: Option<i32>) -> String {
        self.say_within(key, arguments, count, &mut Vec::new())
    }

    /// saying 是正在組的句子，由外到內；引用到其中一句就是循環。
    fn say_within<'a>(
        &'a self,
        key: &'a str,
        arguments: &[Argument],
        count: Option<i32>,
        saying: &mut Vec<String>,
    ) -> String {
        if saying.iter().any(|outer| outer == key) {
            return key.to_string();
        }
        let Some(sentence) = self.sentences().get(key) else {
            return match self.fallback {
                Some(other) => other.say_within(key, arguments, count, saying),
                None => key.to_string(),
            };
        };
        let Some(forms) = parse(sentence) else { return sentence.clone() };
        if forms.len() > 1 && count.is_none() {
            return sentence.clone();
        }

        let singular = count == Some(1) || (count == Some(0) && self.zero_is_singular);
        let mut text = String::new();
        for part in if singular { &forms[0] } else { &forms[forms.len() - 1] } {
            match part {
                Part::Text(value) => text.push_str(value),
                Part::Reference(other) => {
                    saying.push(key.to_string());
                    text.push_str(&self.say_within(other, arguments, count, saying));
                    saying.pop();
                }
                Part::Argument(name) => match arguments.iter().find(|(known, _)| known == name) {
                    Some((_, value)) => write!(text, "{value}").unwrap(),
                    None => return sentence.clone(),
                },
            }
        }
        text
    }
}

/// 一種或兩種寫法（單數、複數）；寫錯時回 None。
pub fn parse(sentence: &str) -> Option<Vec<Vec<Part<'_>>>> {
    let mut forms = vec![Vec::new()];
    let mut rest = sentence;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(" | ") {
            forms.push(Vec::new());
            rest = after;
            continue;
        }
        let (part, after) = if let Some(inside) = rest.strip_prefix("@:{'") {
            let end = inside.find('\'').filter(|&end| end > 0)?;
            (Part::Reference(&inside[..end]), inside[end..].strip_prefix("'}")?)
        } else if let Some(inside) = rest.strip_prefix("{'") {
            let end = inside.find('\'')?;
            (Part::Text(&inside[..end]), inside[end..].strip_prefix("'}")?)
        } else if let Some(inside) = rest.strip_prefix('{') {
            let end = inside.find('}')?;
            let name = &inside[..end];
            let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name.chars().all(|c| c.is_alphanumeric() || c == '_');
            valid.then_some((Part::Argument(name), &inside[end + 1..]))?
        } else {
            let special = rest.find(['{', '}', '@', '$', '|']).unwrap_or(rest.len());
            // " | " 的空格不能先被當成文字。
            let end = rest.find(" | ").map_or(special, |or| or.min(special));
            if end == 0 {
                return None;
            }
            (Part::Text(&rest[..end]), &rest[end..])
        };
        forms.last_mut().unwrap().push(part);
        rest = after;
    }
    (forms.len() <= 2).then_some(forms)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(json: &'static str, key: &str, arguments: &[Argument], count: Option<i32>) -> String {
        Messages::new(json, None, false).say(key, arguments, count)
    }

    #[test]
    fn inserts_arguments_without_parsing_them_again() {
        let json = r#"{"a":"「{name}」有 {n} 個","ok":"好"}"#;
        assert_eq!(say(json, "a", &[("name", &"{n} | @:{'ok'}"), ("n", &3)], None), "「{n} | @:{'ok'}」有 3 個");
    }

    #[test]
    fn picks_singular_or_plural() {
        let json = r#"{"a":"{n} app | {n} apps"}"#;
        for (n, expected) in [(0, "0 apps"), (1, "1 app"), (2, "2 apps")] {
            assert_eq!(say(json, "a", &[("n", &n)], Some(n)), expected);
        }
        assert_eq!(Messages::new(json, None, true).say("a", &[("n", &0)], Some(0)), "0 app");
        assert_eq!(say(json, "a", &[("n", &1)], None), "{n} app | {n} apps");
    }

    #[test]
    fn references_literals_and_loops() {
        assert_eq!(say(r#"{"a":"按「@:{'b'}」{'@|'}","b":"好"}"#, "a", &[], None), "按「好」@|");
        assert_eq!(say(r#"{"a":"1@:{'b'}","b":"2@:{'a'}"}"#, "a", &[], None), "12a");
    }

    #[test]
    fn missing_and_malformed_sentences_never_fail() {
        static OTHER: Messages = Messages::new(r#"{"b":"B {x}"}"#, None, false);
        let messages = Messages::new(r#"{"a":"壞 {","n":"{0}","c":5}"#, Some(&OTHER), false);
        assert_eq!(messages.say("a", &[], None), "壞 {");
        assert_eq!(messages.say("n", &[], None), "{0}");
        assert_eq!(messages.say("b", &[("x", &1)], None), "B 1");
        assert_eq!(messages.say("b", &[], None), "B {x}");
        assert_eq!(messages.say("c", &[], None), "c");
        assert_eq!(say("not json", "a", &[], None), "a");
        for bad in ["a | b | c", "$", "a|b", "@:x", "{a b}", "{}"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
