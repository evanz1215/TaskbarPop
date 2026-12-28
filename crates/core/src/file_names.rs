//! 群組捷徑的檔名。

use crate::config::Group;
use crate::json::same_text;

pub fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c < ' ' || "\"<>|:*?\\/".contains(c) { '_' } else { c }).collect()
}

/// 和 groups 同樣順序的檔名，不含副檔名；換完同名的群組都會加上 id。
pub fn for_groups(groups: &[Group]) -> Vec<String> {
    let mut names: Vec<String> = groups.iter().map(|g| sanitize(&g.name)).collect();
    loop {
        let clashes: Vec<usize> = (0..names.len())
            .filter(|&i| names.iter().enumerate().any(|(j, other)| i != j && same_text(&names[i], other)))
            .collect();
        if clashes.is_empty() {
            return names;
        }
        for i in clashes {
            names[i] = format!("{} ({})", names[i], groups[i].id);
        }
    }
}
