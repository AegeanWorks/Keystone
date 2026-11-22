// 1:1 counterpart of Python keystone/_version.py
pub use crate::version::*;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        assert_eq!(crate::_version::describe()["version"], "0.46.0");
    }
}
