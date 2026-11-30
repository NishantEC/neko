//! A task's title: what the sidebar, the task's band and the window's title show. One function, used by the daemon when it stores a
//! task and by the app when it draws one (so a title stored long ago reads the same way).

/// The longest title, in characters, before it is cut at a word.
pub const MAX: usize = 60;

/// The first line with words in it, its spaces collapsed, cut at a word before [`MAX`] characters with "…". Never more than one
/// line.
pub fn title(words: &str) -> String {
    let line = words.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX {
        return line;
    }
    let cut: String = line.chars().take(MAX).collect();
    let at = cut.rfind(' ').filter(|&i| i >= MAX / 2).unwrap_or(cut.len());
    format!("{}…", cut[..at].trim_end().trim_end_matches([',', ';', ':', '-']))
}

/// The most words of a short title.
pub const SHORT_WORDS: usize = 7;

/// Where a clause ends inside a line: after these, or before these (spaced), outside brackets and quotes.
const CLAUSE_BEFORE: [&str; 14] = [
    " then ", " and then ", " so that ", " so ", " because ", " but ", " while ", " after that", " -- ", " where ", " which ", " that ", " when ", " since ",
];
/// Said to be polite, not to say what is wanted: dropped from the start.
const LEAD_INS: [&str; 14] = [
    "hey", "hi", "hello", "please", "can you", "could you", "would you", "will you", "i want you to", "i need you to", "i'd like you to", "i would like you to", "let's", "lets",
];
/// Words a title never ends on.
const DANGLING: [&str; 17] = ["a", "an", "the", "to", "for", "in", "on", "of", "and", "or", "with", "from", "into", "by", "at", "so", "that"];

/// A thread's title when it starts, from its first message and with no model: the first line's first clause, the leading
/// politeness ("Can you …") dropped, the imperative verb kept, at most [`SHORT_WORDS`] words, brackets kept whole (`multiply(a, b)`,
/// `calc.py`, `fix_login`), no dangling "to" or "the" or trailing punctuation at its end. The words stay whole in the transcript.
pub fn short_title(words: &str) -> String {
    let line = words.lines().map(str::trim).find(|l| l.chars().any(char::is_alphanumeric) && !l.starts_with("```")).unwrap_or("");
    let mut rest: &str = line;
    let mut stripped = false;
    // Politeness first, as often as it comes ("Hey, can you …").
    loop {
        let lower = rest.to_lowercase();
        // A greeting is dropped only when it greets ("Hey, could you …"), not when it is the message ("Hello [thing]").
        let greeting = |l: &str| matches!(l, "hey" | "hi" | "hello");
        let Some(lead) = LEAD_INS.iter().find(|l| {
            lower.strip_prefix(**l).is_some_and(|r| {
                if greeting(l) { r.starts_with([',', '!']) && r.trim_start_matches([',', '!', ' ']).split_whitespace().count() >= 2 } else { r.is_empty() || r.starts_with([' ', ',', '!', '.']) }
            })
        }) else {
            break;
        };
        rest = rest[lead.len()..].trim_start_matches([' ', ',', '!', '.']);
        stripped = true;
    }
    let clause = first_clause(rest);
    let mut tokens = tokens(clause);
    tokens.truncate(SHORT_WORDS);
    while tokens.len() > 1 && tokens.last().is_some_and(|t| DANGLING.contains(&t.to_lowercase().trim_matches(|c: char| !c.is_alphanumeric()))) {
        tokens.pop();
    }
    let mut out = tokens.join(" ");
    out = out.trim_end_matches([',', ';', ':', '.', '!', '?', '-', '\u{2014}', '"', '\'']).trim_end().to_owned();
    // After politeness was dropped a plain lower-case first word is capitalised ("can you fix it" is "Fix it"); otherwise the words are the person's own.
    if stripped
        && let Some(first) = out.split(' ').next()
        && first.chars().all(|c| c.is_ascii_lowercase())
        && let Some(c) = out.chars().next()
    {
        out.replace_range(..c.len_utf8(), &c.to_uppercase().to_string());
    }
    if out.is_empty() { title(words) } else { title(&out) }
}

/// The words up to the end of the first clause: a `,` `;` `:` `.` `?` `!` that ends a thought, or a joining word, outside brackets.
fn first_clause(line: &str) -> &str {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut prev = ' ';
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (n, &(i, c)) in chars.iter().enumerate() {
        match (c, quote) {
            ('(' | '[' | '{', None) => depth += 1,
            (')' | ']' | '}', None) => depth = (depth - 1).max(0),
            ('`', q) => quote = if q.is_some() { None } else { Some('`') },
            ('"', q) => quote = if q.is_some() { None } else { Some('"') },
            _ => {}
        }
        if depth == 0 && quote.is_none() {
            let next = chars.get(n + 1).map(|x| x.1);
            let ends = matches!(c, ',' | ';' | ':' | '.' | '?' | '!') && next.is_none_or(char::is_whitespace) && !(c == '.' && prev.is_ascii_digit() && next.is_none_or(|x| x.is_ascii_digit()));
            if ends {
                return &line[..i];
            }
            if c == ' ' {
                let tail = line[i..].to_lowercase();
                // " and " joins two jobs once the first has said something ("Add a test for it and run it").
                if CLAUSE_BEFORE.iter().any(|p| tail.starts_with(p)) || (tail.starts_with(" and ") && tokens(&line[..i]).len() >= 3) {
                    return &line[..i];
                }
            }
        }
        prev = c;
    }
    line
}

/// The words of a clause, a bracket's contents (and a quote's) staying inside their word.
fn tokens(clause: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut ticks = false;
    for c in clause.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            '`' => ticks = !ticks,
            _ => {}
        }
        if c.is_whitespace() && depth == 0 && !ticks {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(if c.is_whitespace() { ' ' } else { c });
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fifteen first messages as people write them (placeholders only) and the title each starts a thread with.
    #[test]
    fn fifteen_first_messages_get_short_titles() {
        let cases = [
            ("Add a multiply(a, b) function to calc.py and a test for it in test_calc.py, then run the tests with python3 -m unittest and tell me the result.", "Add a multiply(a, b) function to calc.py"),
            ("Can you fix the login bug where Asha's session ends after five minutes?", "Fix the login bug"),
            ("fix the flaky test_sync_retries test", "fix the flaky test_sync_retries test"),
            ("Please rename `fetch_user` to `load_user` everywhere and update the docs.", "Rename `fetch_user` to `load_user` everywhere"),
            ("Refactor the Acme billing module; it has grown too large", "Refactor the Acme billing module"),
            ("Why does the build fail on CI but pass on my laptop?", "Why does the build fail on CI"),
            ("Hey, could you write a README for this project", "Write a README for this project"),
            ("Update the dependencies in Cargo.toml, run the tests, and open a summary of what changed", "Update the dependencies in Cargo.toml"),
            ("I need you to look at src/app.rs and tell me why it panics on an empty list", "Look at src/app.rs"),
            ("Summarise yesterday's notes for Lee.\n\nNotes:\n- miso ate\n- tofu slept", "Summarise yesterday's notes for Lee"),
            ("Draft a reply to the vendor email about the Acme invoice because it is late", "Draft a reply to the vendor email"),
            ("v2.1 release notes", "v2.1 release notes"),
            ("Let's add dark mode to the settings page", "Add dark mode to the settings page"),
            ("Investigate why `cargo test -p core` is slow", "Investigate why `cargo test -p core` is slow"),
            ("ENG-123", "ENG-123"),
        ];
        for (words, want) in cases {
            let got = short_title(words);
            assert_eq!(got, want, "for {words:?}");
            assert!(got.split_whitespace().count() <= SHORT_WORDS + 4, "short: {got}");
            assert!(!got.ends_with(['.', ',', ';', ':', '?', '!']), "no trailing punctuation: {got}");
        }
    }

    #[test]
    fn nothing_to_say_still_gives_the_old_title_and_a_long_identifier_is_cut() {
        assert_eq!(short_title("Hello [fake:plain]"), "Hello [fake:plain]", "a greeting that is the message stays");
        assert_eq!(short_title(""), "");
        assert_eq!(short_title("   \n  "), "");
        assert!(short_title(&"x".repeat(200)).chars().count() <= MAX + 1);
    }

    #[test]
    fn the_first_line_with_words_is_the_title() {
        assert_eq!(title("\n\n  Fix the   build \nthen tell Lee"), "Fix the build");
        assert_eq!(title("one"), "one");
    }

    #[test]
    fn a_long_line_is_cut_at_a_word() {
        let long = "Rename every label in the sidebar so it reads the way a Mac app reads and check each one again tomorrow";
        let t = title(long);
        assert!(t.ends_with('…'));
        assert!(t.chars().count() <= MAX + 1);
        assert!(long.starts_with(t.trim_end_matches('…')));
        let unbroken = "x".repeat(200);
        assert_eq!(title(&unbroken).chars().count(), MAX + 1, "no space: cut at the limit");
    }

    #[test]
    fn a_pasted_message_gives_one_short_line() {
        let pasted = "Look at the failing nightly build, find the cause, fix it, and then write up what happened for Asha and Lee\n\nLogs:\nerror[E0308]: mismatched types\n  at src/app.rs:12";
        let t = title(pasted);
        assert!(!t.contains('\n') && t.chars().count() <= MAX + 1, "{t}");
        assert!(t.starts_with("Look at the failing nightly build"), "{t}");
    }
}
