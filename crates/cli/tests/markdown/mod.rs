//! The parts of the Markdown pages in `pages/`, and of the skill in `skills/lunite/`, for the tests
//! that run what they show: `tests/explain.rs`, on the pages of the diagnostic codes,
//! `tests/primer.rs`, and `tests/skill.rs`.

/// A fenced block of a page.
#[derive(Clone, Debug)]
pub(crate) struct Block {
    /// The tag after the fence, such as `lua`.
    pub(crate) tag: String,
    /// The lines between the fences, each with its line feed.
    pub(crate) text: String,
}

/// The fenced blocks of `section`, in order.
pub(crate) fn blocks(section: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut open: Option<Block> = None;
    for line in section.lines() {
        match (line.strip_prefix("```"), open.as_mut()) {
            (Some(tag), None) => {
                open = Some(Block {
                    tag: tag.into(),
                    text: String::new(),
                });
            }
            (Some(_), Some(_)) => blocks.extend(open.take()),
            (None, Some(block)) => block.text.extend([line, "\n"]),
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "a block doesn't end: {section}");
    blocks
}

/// Checks that each line of `page` ends without blanks, and that each outside its blocks fits a
/// terminal of 80 columns, which shows the page as it is.
pub(crate) fn assert_fits_a_terminal(page: &str) {
    let mut code = false;
    for line in page.lines() {
        assert_eq!(line, line.trim_end());
        if line.starts_with("```") {
            code = !code;
        } else if !code {
            assert!(line.chars().count() <= 80, "{line}");
        }
    }
}
