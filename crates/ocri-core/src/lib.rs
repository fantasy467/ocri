pub mod catalog;
pub mod config;
pub mod error;
pub mod model;

pub use config::Config;
pub use error::format_translate_error;
pub use model::{Language, TranslateData, TranslateRequest, TranslateResult};

/// 按 key 将列表中的 `from_key` 项移动到 `to_key` 项原来的位置。
/// 若两个 key 任一不存在或相同则不做修改并返回 false。
pub fn reorder_vec_by_key<T>(
    items: &mut Vec<T>,
    from_key: &str,
    to_key: &str,
    key_of: impl Fn(&T) -> &str,
) -> bool {
    if from_key == to_key {
        return false;
    }
    let Some(from) = items.iter().position(|item| key_of(item) == from_key) else {
        return false;
    };
    let Some(to) = items.iter().position(|item| key_of(item) == to_key) else {
        return false;
    };
    let moved = items.remove(from);
    items.insert(to, moved);
    true
}

#[cfg(test)]
mod order_tests {
    use super::reorder_vec_by_key;

    fn keys(items: &[String]) -> Vec<&str> {
        items.iter().map(|s| s.as_str()).collect()
    }

    #[test]
    fn reorder_moves_item_to_target_position() {
        let mut items: Vec<String> = ["a", "b", "c", "d"].into_iter().map(String::from).collect();
        assert!(reorder_vec_by_key(&mut items, "a", "c", |s| s.as_str()));
        assert_eq!(keys(&items), vec!["b", "c", "a", "d"]);
        assert!(reorder_vec_by_key(&mut items, "d", "b", |s| s.as_str()));
        assert_eq!(keys(&items), vec!["d", "b", "c", "a"]);
        assert!(!reorder_vec_by_key(&mut items, "a", "a", |s| s.as_str()));
        assert!(!reorder_vec_by_key(&mut items, "missing", "a", |s| s.as_str()));
        assert!(!reorder_vec_by_key(&mut items, "a", "missing", |s| s.as_str()));
        assert_eq!(keys(&items), vec!["d", "b", "c", "a"]);
    }
}
