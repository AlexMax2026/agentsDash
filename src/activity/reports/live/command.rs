pub(super) const READS: &[&str] = &[
    "[", "[[", "awk", "basename", "break", "cat", "cd", "cmp", "column", "command", "continue",
    "cut", "date", "df", "diff", "dirname", "du", "echo", "egrep", "exit", "false", "file", "find",
    "git", "grep", "head", "jq", "ls", "lsof", "nl", "pgrep", "printf", "ps", "pwd", "read", "rg",
    "sed", "seq", "sleep", "sort", "stat", "strings", "sw_vers", "tail", "test", "tr", "true",
    "type", "uname", "uniq", "wait", "wc", "which", "xxd",
];
pub(super) const GIT_READS: &[&str] = &[
    "blame",
    "branch",
    "cat-file",
    "config",
    "describe",
    "diff",
    "for-each-ref",
    "grep",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "remote",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "stash",
    "status",
    "tag",
    "worktree",
];
const GRAMMAR: &[&str] = &[
    "!", "do", "done", "elif", "else", "esac", "fi", "if", "in", "then", "time", "until", "while",
    "{", "}",
];
const QUIET: &[&str] = &[
    "2>&1",
    ">&2",
    "&>/dev/null",
    "2>/dev/null",
    ">/dev/null",
    "2> /dev/null",
    "> /dev/null",
];

/// Claude Code writes down when a command starts, but only if the command can change something. A
/// missing start row therefore means nothing for a read-only one. Unknown commands count as changes.
pub(super) fn changes(command: &str) -> bool {
    let mut bare = unquoted(command);
    for text in QUIET {
        bare = bare.replace(text, "");
    }
    bare.contains('>')
        || bare.contains("<<")
        || bare
            .split([';', '|', '\n', '&', '(', ')'])
            .any(part_changes)
}

fn part_changes(part: &str) -> bool {
    let mut words = part
        .split_whitespace()
        .skip_while(|w| GRAMMAR.contains(w) || assignment(w));
    let Some(first) = words.next() else {
        return false;
    };
    let name = first.trim_matches(['`', '$']);
    let name = crate::activity::adapters::program_name(name);
    if name == "for" || name.is_empty() || name.starts_with(['#', '\u{0}', '"']) {
        return false;
    }
    if !READS.contains(&name) {
        return true;
    }
    match name {
        "git" => words
            .find(|w| !w.starts_with(['-', '\u{0}']) && !w.contains('/'))
            .is_some_and(|w| !GIT_READS.contains(&w)),
        "sed" => words.any(|w| w.starts_with("-i")),
        "find" => words.any(|w| matches!(w, "-delete" | "-exec")),
        _ => false,
    }
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.starts_with(|c: char| c.is_ascii_digit())
            && !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Replace each quoted text with one NUL, so nothing inside it reads as a command.
fn unquoted(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut rest = command;
    while let Some(at) = rest.find(['"', '\'']) {
        let quote = rest.as_bytes()[at];
        let body = &rest[at + 1..];
        let mut escaped = false;
        let end = body.bytes().position(|b| {
            let closes = b == quote && !escaped;
            escaped = quote == b'"' && b == b'\\' && !escaped;
            closes
        });
        out.push_str(&rest[..at]);
        let Some(end) = end else {
            out.push(quote as char);
            rest = body;
            continue;
        };
        out.push('\u{0}');
        rest = &body[end + 1..];
    }
    out.push_str(rest);
    out
}
