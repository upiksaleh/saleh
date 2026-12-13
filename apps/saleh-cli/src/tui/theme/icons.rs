use std::ffi::OsString;

/// The symbols the interface draws, in a Unicode set and a plain ASCII set.
///
/// Every Unicode symbol is one cell wide in common terminals. The ASCII set is for terminals
/// and fonts that lack them.
pub(in crate::tui) struct Icons {
    pub play: &'static str,
    pub pause: &'static str,
    pub back: &'static str,
    pub forward: &'static str,
    pub bookmark: &'static str,
    pub recitation: &'static str,
    pub done: &'static str,
    pub menu: &'static str,
    pub brand: &'static str,
    pub search: &'static str,
    pub path: &'static str,
    pub cursor: &'static str,
    pub track: &'static str,
    pub thumb: &'static str,
    pub repeat: &'static str,
    pub times: &'static str,
}

pub(in crate::tui) const UNICODE: Icons = Icons {
    play: "▶",
    pause: "❚❚",
    back: "◀◀",
    forward: "▶▶",
    bookmark: "●",
    recitation: "♪",
    done: "✓",
    menu: "≡",
    brand: "◆",
    search: "⌕",
    path: "›",
    cursor: "▌",
    track: "━",
    thumb: "●",
    repeat: "↻",
    times: "×",
};

pub(in crate::tui) const ASCII: Icons = Icons {
    play: ">",
    pause: "||",
    back: "<<",
    forward: ">>",
    bookmark: "*",
    recitation: "#",
    done: "+",
    menu: "=",
    brand: "+",
    search: "/",
    path: ">",
    cursor: "|",
    track: "=",
    thumb: "o",
    repeat: "@",
    times: "x",
};

/// Chooses ASCII when the locale names a character set other than UTF-8.
pub(in crate::tui) fn ascii_by_default(mut env: impl FnMut(&str) -> Option<OsString>) -> bool {
    ["LC_ALL", "LC_CTYPE", "LANG"]
        .into_iter()
        .filter_map(&mut env)
        .find(|value| !value.is_empty())
        .is_some_and(|locale| {
            let locale = locale.to_string_lossy().to_ascii_lowercase();
            !locale.contains("utf-8") && !locale.contains("utf8")
        })
}
