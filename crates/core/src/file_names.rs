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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_clashing_names_get_the_id_and_all_stay_unique() {
        for (groups, expected) in [
            (vec![("one", "A/B"), ("two", "a:b"), ("dev", "開發")], ["A_B (one)", "a_b (two)", "開發"]),
            (vec![("a", "X"), ("b", "X"), ("c", "X (a)")], ["X (a) (a)", "X (b)", "X (a) (c)"]),
            (vec![("a", "a/b:c?開發"), ("b", "\u{1}\\"), ("c", "正常 .")], ["a_b_c_開發", "__", "正常 ."]),
        ] {
            let groups: Vec<Group> =
                groups.into_iter().map(|(id, name)| Group { id: id.into(), name: name.into(), items: vec![], icon: None }).collect();
            assert_eq!(for_groups(&groups), expected);
        }
    }
}
