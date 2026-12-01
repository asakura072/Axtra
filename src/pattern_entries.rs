// Native text operations that need an extended matcher when the program can
// construct a regex. The interpreter supports these through its normal ABI.
macro_rules! regex_pattern_entries {
    ($callback:ident) => {
        $callback! {
            PAT_NOT => ax_pat_not_regex,
            TEXT_CONTAINS => ax_text_contains_regex,
            TEXT_STARTS => ax_text_starts_regex,
            TEXT_ENDS => ax_text_ends_regex,
            TEXT_FIND => ax_text_find_regex,
            TEXT_SPLIT => ax_text_split_regex,
            TEXT_REPLACE => ax_text_replace_regex,
            TEXT_REMOVE => ax_text_remove_regex,
            TEXT_REMOVE_PREFIX => ax_text_remove_prefix_regex,
            TEXT_REMOVE_SUFFIX => ax_text_remove_suffix_regex,
        }
    };
}

pub(crate) use regex_pattern_entries;
