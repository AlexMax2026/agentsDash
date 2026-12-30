//! What a tool call prints: file contents, search results or Git output. Only this fixed
//! kind reaches the store, never the command itself.
use super::V;
use serde::{Deserialize, Serialize};

// A command line with several programs counts toward the kind that usually prints the most.
// The order below follows the mean output size in real logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Read,
    Git,
    Search,
}

const READS: &[&str] = &[
    "awk",
    "bat",
    "cat",
    "cut",
    "gawk",
    "head",
    "hexdump",
    "jq",
    "less",
    "more",
    "nl",
    "pdftotext",
    "plutil",
    "sed",
    "strings",
    "tail",
    "xxd",
];
const SEARCHES: &[&str] = &[
    "ag", "du", "egrep", "fd", "fgrep", "file", "find", "grep", "locate", "ls", "mdfind", "rg",
    "stat", "tree", "wc", "which",
];
// After a pipe these reshape another program's output.
const FILTERS: &[&str] = &[
    "awk", "cat", "column", "cut", "egrep", "fgrep", "fold", "gawk", "grep", "head", "jq", "less",
    "more", "nl", "rev", "rg", "sed", "sort", "strings", "tail", "tee", "tr", "uniq", "wc",
    "xargs", "xxd",
];
const PREFIXES: &[&str] = &[
    "!", "builtin", "command", "do", "elif", "else", "env", "exec", "if", "noglob", "nohup",
    "sudo", "then", "time", "until", "while", "{",
];
const SILENT: &[&str] = &[
    "((", ":", "[", "[[", "alias", "break", "case", "cd", "chmod", "chown", "continue", "cp",
    "declare", "done", "echo", "esac", "exit", "export", "false", "fi", "for", "function", "in",
    "kill", "ln", "local", "mkdir", "mv", "popd", "printf", "pushd", "read", "readonly", "return",
    "rm", "select", "set", "setopt", "shift", "shopt", "sleep", "source", ".", "test", "touch",
    "trap", "true", "typeset", "ulimit", "unset", "wait", "}",
];

/// The shell commands in a call's arguments. Codex passes JSON text or a script for its exec tool.
pub(crate) fn commands(tool: &str, input: &V) -> Vec<String> {
    let parsed;
    let input = match input.as_str() {
        Some(script) if tool == "exec" => return script_commands(script),
        Some(text) => {
            parsed = serde_json::from_str(text).unwrap_or(V::Null);
            &parsed
        }
        None => input,
    };
    let command = ["command", "cmd", "CommandLine"]
        .iter()
        .map(|key| &input[key])
        .find(|v| !v.is_null())
        .unwrap_or(&V::Null);
    // An argument list such as ["bash", "-lc", script] ends with the script.
    let command = command.as_array().and_then(|a| a.last()).unwrap_or(command);
    command.as_str().map(String::from).into_iter().collect()
}

impl Purpose {
    pub(super) fn of(tool: &str, input: &V) -> Option<Self> {
        match tool.to_ascii_lowercase().as_str() {
            "grep" | "glob" | "ls" | "grep_search" | "find_by_name" | "list_dir" => {
                return Some(Self::Search);
            }
            "view_file" => return Some(Self::Read),
            _ => (),
        }
        let commands = commands(tool, input);
        commands.iter().filter_map(|c| Self::command(c)).min()
    }

    fn command(text: &str) -> Option<Self> {
        statements(text).iter().filter_map(Self::statement).min()
    }

    fn statement(s: &Statement) -> Option<Self> {
        if s.redirected {
            return None;
        }
        let programs: Vec<_> = s.stages.iter().filter_map(|stage| program(stage)).collect();
        let (name, args) = programs
            .iter()
            .rev()
            .find(|(name, _)| !FILTERS.contains(name))
            .or(programs.first())?;
        if SILENT.contains(name) || (*name == "sed" && args.iter().any(|a| a.starts_with("-i"))) {
            None
        } else if READS.contains(name) {
            Some(Self::Read)
        } else if SEARCHES.contains(name) {
            Some(Self::Search)
        } else {
            matches!(*name, "git" | "gh").then_some(Self::Git)
        }
    }
}

/// It only shows what exists already.
pub(crate) fn prints(program: &str) -> bool {
    READS.contains(&program) || SEARCHES.contains(&program) || FILTERS.contains(&program)
}

pub(crate) fn silent(program: &str) -> bool {
    SILENT.contains(&program)
}

pub(crate) fn program(stage: &[String]) -> Option<(&str, &[String])> {
    let mut words = stage;
    let skip = |words: &mut &[String], test: fn(&str) -> bool| {
        while words.first().is_some_and(|w| test(w)) {
            *words = &words[1..];
        }
    };
    skip(&mut words, |w| PREFIXES.contains(&w) || assignment(w));
    for (wrapper, option) in [
        (
            "xargs",
            (|w| w.starts_with(['-', QUOTED])) as fn(&str) -> bool,
        ),
        ("/usr/bin/time", |w| w.starts_with('-')),
        ("nice", |w| w.starts_with('-')),
        ("timeout", |w| w.starts_with('-')),
        ("gtimeout", |w| w.starts_with('-')),
    ] {
        if words.len() > 1 && words[0] == wrapper {
            words = &words[1..];
            skip(&mut words, option);
            skip(&mut words, |w| w.starts_with(|c: char| c.is_ascii_digit()));
        }
    }
    let (name, args) = words.split_first()?;
    Some((program_name(name), args))
}

/// A PowerShell invocation can occur in a log read on either platform.
pub(crate) fn program_name(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let executable = name
        .get(name.len().saturating_sub(4)..)
        .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".exe"));
    let name = if executable {
        &name[..name.len() - 4]
    } else {
        name
    };
    if name.eq_ignore_ascii_case("Get-Content") {
        return "cat";
    }
    if name.eq_ignore_ascii_case("Get-ChildItem") {
        return "ls";
    }
    if name.eq_ignore_ascii_case("Select-String") {
        return "grep";
    }
    if executable && name.bytes().any(|c| c.is_ascii_uppercase()) {
        for &known in READS.iter().chain(SEARCHES).chain(&["git", "gh"]) {
            if name.eq_ignore_ascii_case(known) {
                return known;
            }
        }
    }
    name
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name
                .trim_end_matches('+')
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[derive(Default)]
pub(crate) struct Statement {
    pub stages: Vec<Vec<String>>,
    redirected: bool,
    /// The file that receives its output, as written.
    pub target: Option<String>,
    pub heredoc: bool,
}

// Stands for a quoted text, so nothing inside it reads as a program.
const QUOTED: char = '\0';

// Enough shell to find the programs that print. Unusual syntax yields unknown names,
// which leave the call in the general Commands group.
pub(crate) fn statements(text: &str) -> Vec<Statement> {
    let mut all = Vec::new();
    let mut now = Statement::default();
    let mut stage = Vec::new();
    let mut word = String::new();
    let mut heredocs: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    macro_rules! end {
        (word) => {
            if !word.is_empty() {
                stage.push(std::mem::take(&mut word));
            }
        };
        (stage) => {
            end!(word);
            if !stage.is_empty() {
                now.stages.push(std::mem::take(&mut stage));
            }
        };
        (statement) => {
            end!(stage);
            all.push(std::mem::take(&mut now));
        };
    }
    while let Some(c) = chars.next() {
        match c {
            quote @ ('\'' | '"') => {
                let start = chars.clone();
                let mut length = 0;
                while let Some(q) = chars.next() {
                    if q == quote {
                        break;
                    }
                    length += 1;
                    if quote == '"' && q == '\\' && chars.next().is_some() {
                        length += 1;
                    }
                }
                if stage.is_empty() && word.is_empty() {
                    let path: String = start.take(length).collect();
                    if path.contains('\\')
                        && path
                            .get(path.len().saturating_sub(4)..)
                            .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe"))
                    {
                        word = path;
                        continue;
                    }
                }
                word.push(QUOTED);
            }
            '\\' if word.as_bytes().get(1) == Some(&b':')
                || word.starts_with(".\\")
                || (word == "." && chars.peek().is_some_and(|c| c.is_ascii_alphanumeric())) =>
            {
                word.push(c)
            }
            '\\' => {
                if let Some(next) = chars.next().filter(|n| *n != '\n') {
                    word.push(next);
                }
            }
            '#' if word.is_empty() => while chars.next_if(|n| *n != '\n').is_some() {},
            '\n' => {
                end!(statement);
                for delimiter in heredocs.drain(..) {
                    loop {
                        let mut line = String::new();
                        while let Some(next) = chars.next_if(|n| *n != '\n') {
                            line.push(next);
                        }
                        if chars.next().is_none() || line.trim() == delimiter {
                            break;
                        }
                    }
                }
            }
            '<' if chars.next_if_eq(&'<').is_some() => {
                if chars.next_if_eq(&'<').is_none() {
                    while chars
                        .next_if(|n| matches!(n, '-' | ' ' | '\'' | '"' | '\\'))
                        .is_some()
                    {}
                    let mut delimiter = String::new();
                    while let Some(n) = chars.next_if(|n| n.is_alphanumeric() || *n == '_') {
                        delimiter.push(n);
                    }
                    chars.next_if(|n| matches!(n, '\'' | '"'));
                    heredocs.push(delimiter);
                    now.heredoc = true;
                }
                end!(word);
            }
            '>' => {
                let descriptor = word.chars().all(|d| d.is_ascii_digit());
                let stdout = !descriptor || matches!(word.as_str(), "" | "1");
                if descriptor {
                    word.clear();
                }
                end!(word);
                chars.next_if(|n| matches!(n, '>' | '|'));
                let file = chars.next_if_eq(&'&').is_none();
                if file {
                    now.redirected |= stdout;
                    while chars.next_if(|n| *n == ' ').is_some() {}
                }
                // The target is not a word of the command.
                let mut target = String::new();
                while let Some(n) = chars.next_if(|n| !n.is_whitespace() && !";|&()`".contains(*n))
                {
                    if matches!(n, '\'' | '"') {
                        target.extend(chars.by_ref().take_while(|q| *q != n));
                    } else {
                        target.push(n);
                    }
                }
                if file && stdout {
                    now.target = Some(target);
                }
            }
            '&' if chars.peek() == Some(&'>') => {}
            '|' => {
                if chars.next_if_eq(&'|').is_some() {
                    end!(statement);
                } else {
                    chars.next_if_eq(&'&');
                    end!(stage);
                }
            }
            ';' | '&' | '(' | ')' | '`' => {
                end!(statement);
            }
            c if c.is_whitespace() => end!(word),
            c => word.push(c),
        }
    }
    end!(statement);
    all
}

// Codex scripts pass a command as `cmd: "..."`, or as the argument of a stored helper,
// `eval(load("run"))("...")`.
fn script_commands(script: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut chars = script.char_indices();
    while let Some((start, quote)) = chars.next() {
        if !matches!(quote, '"' | '\'' | '`') {
            continue;
        }
        let mut text = String::new();
        while let Some((_, c)) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some((_, 'n')) => text.push('\n'),
                    Some((_, 't')) => text.push('\t'),
                    Some((_, next)) => text.push(next),
                    None => (),
                },
                c if c == quote => break,
                c => text.push(c),
            }
        }
        let before = script[..start].trim_end();
        let key = before
            .strip_suffix(':')
            .map(|k| k.trim_end().trim_end_matches(['"', '\'']));
        if key.is_some_and(|k| k.ends_with("cmd"))
            || before
                .strip_suffix("String.raw")
                .unwrap_or(before)
                .ends_with(")(")
        {
            found.push(text);
        }
    }
    found
}
