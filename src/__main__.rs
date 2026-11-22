// 1:1 counterpart of Python keystone/__main__.py
pub use crate::cli::*;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let doc = crate::__main__::describe_cli(); assert_eq!(doc["engine"], "rust");
    }
}
