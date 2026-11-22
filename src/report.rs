// 1:1 counterpart of Python keystone/ui/report.py
pub use crate::ui::describe_canvas;


#[cfg(test)]
mod tests {
    #[test]
    fn behaviour_matches_reference() {
        let c = crate::canvas::Canvas::new(); assert_eq!(crate::report::describe_canvas(&c, false, true)["visible"], true);
    }
}
