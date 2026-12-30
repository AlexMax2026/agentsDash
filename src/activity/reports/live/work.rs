use super::{
    super::words::Action,
    command::{GIT_READS, READS},
};
use crate::activity::adapters::{call_kind, commands, prints, program, silent, statements};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// A call that does several of these counts as the last one among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Work {
    /// Notes of the model, such as its plan or a message to another agent.
    Think,
    Read,
    Run,
    Edit,
    /// Lasts as long as the subagents it started. They have lines of their own.
    Agents,
    /// Lasts until the user answers.
    Ask,
}

const CODE: &[&str] = &[
    "bash",
    "bun",
    "deno",
    "node",
    "osascript",
    "perl",
    "python",
    "python3",
    "ruby",
    "sh",
    "zsh",
];
const WRITES: &[&str] = &["apply_patch", "patch", "tee"];
// These change files too, but not with anything that the model wrote.
const MOVES: &[&str] = &[
    "cp", "ditto", "find", "install", "ln", "mv", "rm", "rmdir", "rsync", "scp", "tar", "touch",
    "trash", "truncate", "unzip",
];
// These only show facts about this Mac or compare files, so another program takes the time.
const SHOWS: &[&str] = &[
    "comm", "hostname", "id", "locale", "sysctl", "top", "uptime", "vm_stat", "whoami",
];
const SAVES: &[&str] = &[
    ".write_bytes(",
    ".write_text(",
    "File.write",
    "appendFile",
    "json.dump(",
    "os.remove(",
    "os.rename(",
    "os.replace(",
    "shutil.",
    "writeFile",
];

impl Work {
    /// None when only the arguments tell.
    pub(super) fn named(tool: &str) -> Option<Self> {
        // Connectors put their own name in front.
        let name = tool.rsplit("__").next().unwrap_or(tool);
        Some(match Action::of(name) {
            Some(Action::Ask) => Self::Ask,
            Some(Action::Start) => Self::Agents,
            Some(Action::Message | Action::Plan) => Self::Think,
            Some(Action::Edit | Action::Write) => Self::Edit,
            Some(Action::Read | Action::Search) => Self::Read,
            Some(Action::Run) | None => return Self::other(tool, name),
        })
    }

    fn other(tool: &str, name: &str) -> Option<Self> {
        Some(match name {
            "ExitPlanMode" | "exit_plan_mode" => Self::Ask,
            "Workflow" | "wait_agent" => Self::Agents,
            "ListAgents"
            | "MarkChapter"
            | "SendUserFile"
            | "Skill"
            | "StructuredOutput"
            | "SubagentHandback"
            | "TaskCreate"
            | "TaskGet"
            | "TaskList"
            | "TaskUpdate"
            | "ToolSearch"
            | "enter_plan_mode"
            | "followup_task"
            | "list_agents"
            | "mark_chapter"
            | "request_user_input_async"
            | "send_message_to_user_async"
            | "wrap_up" => Self::Think,
            _ if tool == "exec" || call_kind(tool) == "Command" => return None,
            _ if tool == "web__run" || reads(name) => Self::Read,
            _ => Self::Run,
        })
    }
}

/// As the reader of the logs keeps it: the kind of work, and one bit for a change to a file.
impl From<u8> for Work {
    fn from(kept: u8) -> Self {
        match kept & 7 {
            0 => Self::Think,
            1 => Self::Read,
            3 => Self::Edit,
            4 => Self::Agents,
            5 => Self::Ask,
            _ => Self::Run,
        }
    }
}

pub(super) struct Task {
    pub work: Work,
    /// The model wrote a change to a file, not only a command.
    pub edits: bool,
    pub program: Option<String>,
}
impl Task {
    fn new(work: Work) -> Self {
        Self {
            work,
            edits: work == Work::Edit,
            program: None,
        }
    }

    pub(super) fn kept(&self) -> u8 {
        self.work as u8 | (u8::from(self.edits) << 3)
    }
    pub(super) fn from_kept(kept: u8) -> Self {
        Self {
            work: kept.into(),
            edits: kept & 8 != 0,
            program: None,
        }
    }

    /// The arguments are missing if the transcript is.
    pub(super) fn of(tool: &str, input: Option<&Value>) -> Self {
        match Work::named(tool) {
            None => {
                let input = input.unwrap_or(&Value::Null);
                let shell = commands(tool, input).into_iter().map(|c| command(&c));
                let script = input.as_str().filter(|_| tool == "exec").unwrap_or("");
                let parts: Vec<_> = shell.chain(called(script).map(Self::new)).collect();
                let edits = parts.iter().any(|part| part.edits);
                let main = parts.into_iter().max_by_key(|part| part.work);
                let main = main.unwrap_or_else(|| Self::new(Work::Run));
                Self { edits, ..main }
            }
            Some(Work::Edit) if input.is_some_and(notes) => Self::new(Work::Run),
            Some(work) => Self::new(work),
        }
    }
}

fn notes(input: &Value) -> bool {
    let place = ["file_path", "path", "Path", "TargetFile"]
        .iter()
        .find_map(|key| input[key].as_str());
    place.is_some_and(|place| temporary(place, &HashSet::new()))
}

fn reads(name: &str) -> bool {
    const VERBS: &[&str] = &[
        "describe",
        "fetch",
        "find",
        "get",
        "glob",
        "grep",
        "list",
        "logs",
        "ls",
        "query",
        "read",
        "screenshot",
        "search",
        "view",
    ];
    let mut words = String::new();
    let mut small = false;
    for c in name.chars() {
        if small && c.is_uppercase() {
            words.push('_');
        }
        small = c.is_lowercase();
        words.push(c.to_ascii_lowercase());
    }
    let mut words = words.split(['_', '-']).take(2);
    words.any(|w| VERBS.contains(&w))
}

/// The tools that a Codex script calls, apart from the ones that run a command.
fn called(script: &str) -> impl Iterator<Item = Work> {
    script.split("tools.").skip(1).filter_map(|rest| {
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        Work::named(&rest[..end.unwrap_or(rest.len())])
    })
}

/// Builds and tests take the time, so a program that runs outranks the files that the same command
/// reads or changes. Only such a program has a name here.
fn command(text: &str) -> Task {
    let own = functions(text);
    let statements = statements(text);
    let mut folders = HashSet::new();
    let mut values = HashMap::new();
    let mut runs: Option<(Weight, String)> = None;
    let (mut looks, mut changes, mut edits, mut list) = (false, false, false, false);
    for s in &statements {
        for word in s.stages.iter().flatten() {
            if let Some((name, value)) = word.split_once('=') {
                if temporary(value, &folders) {
                    folders.insert(name);
                }
                values.insert(name, value);
            }
        }
        let words = list;
        list = (s.stages.last().and_then(|stage| stage.last())).is_some_and(|w| w.ends_with('='));
        // The words of an array are not programs.
        if words {
            continue;
        }
        let mut wrote = (s.target.iter()).any(|target| !temporary(target, &folders));
        changes |= wrote;
        let mut ran = false;
        for (name, args) in s.stages.iter().filter_map(|stage| program(stage)) {
            // Copies and clean-ups end with the place they change.
            let kept = args.last().is_none_or(|place| !temporary(place, &folders));
            match part(name, args, s.heredoc, text) {
                Some(Work::Run) if !own.contains(name) => {
                    ran = true;
                    // Quick steps come before the long one.
                    let found = title(name, args, &values);
                    if runs.as_ref().is_none_or(|(most, _)| found.0 >= *most) {
                        runs = Some(found);
                    }
                }
                Some(Work::Edit) => {
                    changes |= kept;
                    wrote |= kept && !MOVES.contains(&name);
                }
                Some(Work::Read) => looks = true,
                _ => {}
            }
        }
        // The output of a program is nothing that the model wrote.
        edits |= wrote && (s.heredoc || !ran);
    }
    let work = match (&runs, changes, looks) {
        (None, true, _) => Work::Edit,
        (None, _, true) => Work::Read,
        _ => Work::Run,
    };
    Task {
        work,
        edits,
        program: runs.map(|(_, name)| name),
    }
}

/// How likely a program takes most of the time that its command does.
#[derive(PartialEq, PartialOrd)]
enum Weight {
    Unknown,
    Git,
    /// A pause, or code that the command itself holds.
    Small,
    Program,
}

/// A program as people call it, such as `cargo test`, `git push` or `check.py`. `values` are the
/// variables that the command sets.
fn title(name: &str, args: &[String], values: &HashMap<&str, &str>) -> (Weight, String) {
    let file = |path: &'_ str| {
        path.rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let word = |i: usize| {
        let word = args.get(i).map_or("", String::as_str);
        let plain = |c: char| c.is_ascii_lowercase() || matches!(c, '-' | ':');
        let plain = word.chars().all(plain) && !word.starts_with('-') && !word.is_empty();
        plain.then_some(word)
    };
    let set = name.strip_prefix('$').and_then(|name| values.get(name));
    let mut title = set.map_or_else(|| name.to_owned(), |path| file(path));
    let mut weight = Weight::Program;
    if CODE.contains(&&*title) {
        // The script says more than the program that reads it.
        match args.first().filter(|path| !path.starts_with('-')) {
            Some(path) if path.contains('.') => title = file(path),
            _ => weight = Weight::Small,
        }
    } else if title == "git" {
        weight = Weight::Git;
        title = format!("git {}", verb(args));
    } else if title == "sleep" {
        weight = Weight::Small;
    } else if title == "caffeinate" && args.first().is_some_and(|a| a == "-w") {
        // It only waits for another process.
        (weight, title) = (Weight::Small, "wait".into());
    } else if !title.contains('.')
        && let Some(first) = word(0)
    {
        title = format!("{title} {first}");
        if let Some(second) = word(1).filter(|_| first == "run") {
            title = format!("{title} {second}");
        }
    }
    let known = |c: char| c.is_ascii_alphanumeric() || " ._+-:".contains(c);
    if title.chars().all(known) && title.len() <= 32 {
        (weight, title)
    } else {
        (Weight::Unknown, "commands".into())
    }
}

/// Agents keep notes and outputs in temporary folders, often behind a variable. None of the user's
/// files changes there.
fn temporary(path: &str, folders: &HashSet<&str>) -> bool {
    match path.strip_prefix('$') {
        Some(name) => {
            let name = name.trim_start_matches('{');
            let end = name.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            let name = &name[..end.unwrap_or(name.len())];
            name == "TMPDIR" || folders.contains(name)
        }
        None => [
            "/dev/",
            "/private/tmp/",
            "/private/var/folders/",
            "/tmp/",
            "/var/folders/",
        ]
        .iter()
        .any(|folder| path.starts_with(folder)),
    }
}

/// The functions that a command defines. Their bodies count on their own.
fn functions(text: &str) -> HashSet<&str> {
    text.match_indices("()")
        .filter_map(|(at, _)| {
            let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
            text[..at].trim_end().rsplit(|c| !word(c)).next()
        })
        .collect()
}

/// What one program does. None for shell grammar and small helpers, which say nothing by themselves.
fn part(name: &str, args: &[String], heredoc: bool, text: &str) -> Option<Work> {
    let mut options = args.iter().filter(|a| a.starts_with('-'));
    Some(match name {
        // Something else runs in the meantime.
        "sleep" | "wait" => Work::Run,
        "git" => git(args),
        "gh" => {
            let mut words = args.iter().filter(|a| !a.starts_with('-')).take(2);
            let looks =
                |w: &String| matches!(w.as_str(), "api" | "checks" | "diff" | "list" | "view");
            if words.any(looks) {
                Work::Read
            } else {
                Work::Run
            }
        }
        "find" => match args.iter().position(|a| a.starts_with("-exec")) {
            Some(at) => {
                let (name, args) = program(&args[at + 1..])?;
                return part(name, args, heredoc, text);
            }
            None if options.any(|o| o == "-delete") => Work::Edit,
            None => Work::Read,
        },
        "sed" | "perl"
            if options
                .clone()
                .any(|o| !o.starts_with("--") && o.contains('i')) =>
        {
            Work::Edit
        }
        _ if CODE.contains(&name) => {
            let inline = heredoc || options.any(|o| matches!(o.as_str(), "-c" | "-e"));
            if inline && saves(text) {
                Work::Edit
            } else {
                Work::Run
            }
        }
        // It repeats the text that the command itself holds.
        "cat" if heredoc => return None,
        _ if WRITES.contains(&name) || MOVES.contains(&name) => Work::Edit,
        _ if silent(name)
            || name.starts_with('-')
            || !name.contains(|c: char| c.is_alphanumeric() || c == '\0') =>
        {
            return None;
        }
        _ if prints(name) || READS.contains(&name) || SHOWS.contains(&name) => Work::Read,
        _ => Work::Run,
    })
}

fn verb(args: &[String]) -> &str {
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        match word {
            "-C" | "-c" => drop(words.next()),
            _ if word.starts_with('-') => {}
            _ => return word,
        }
    }
    ""
}

fn git(args: &[String]) -> Work {
    let name = verb(args);
    if GIT_READS.contains(&name) || matches!(name, "" | "check-ignore" | "reflog") {
        Work::Read
    } else {
        Work::Run
    }
}

fn saves(code: &str) -> bool {
    let printed = |at: usize| ["stdout", "stderr"].iter().any(|s| code[..at].ends_with(s));
    SAVES.iter().any(|s| code.contains(s))
        || code.match_indices(".write(").any(|(at, _)| !printed(at))
}
