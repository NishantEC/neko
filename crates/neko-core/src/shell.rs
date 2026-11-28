//! A command line read the way a shell reads it, far enough for Neko's policy to judge it (docs/knowledge/permissions.md, "Always
//! allow"). Hand-written, no dependency: quotes, backslashes, the separators `;` `&&` `||` `|` `|&` `&` and new lines, `$( )`,
//! backticks, `<( )`, redirects, subshells and groups, comments and `NAME=value` prefixes.
//!
//! It never runs anything and never expands anything. What it cannot see through (a substitution, a redirect into a file, a subshell,
//! a quote left open) makes the line **opaque**: no "always" rule covers an opaque line, so it is asked about every time.

/// One simple command: its words, unquoted, and whether `NAME=value` words stood before its program (they were taken off).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Simple {
    pub words: Vec<String>,
    pub assigns: bool,
}

impl Simple {
    /// The program as written (`cargo`, `./x.sh`, `/usr/bin/git`).
    pub fn program(&self) -> &str {
        self.words.first().map_or("", String::as_str)
    }

    /// The program's own name, without its folder (`git` for `/usr/bin/git`).
    pub fn name(&self) -> &str {
        let p = self.program();
        p.rsplit('/').next().unwrap_or(p)
    }

    pub fn args(&self) -> &[String] {
        self.words.get(1..).unwrap_or(&[])
    }
}

/// A command line, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// The simple commands, in order, whatever separated them.
    pub commands: Vec<Simple>,
    /// Something Neko cannot see through: a substitution, a redirect into or out of a file, a here-document, a subshell or a group,
    /// a quote left open.
    pub opaque: bool,
    /// What `$( )`, backticks and `<( )` hold, each a command line of its own.
    pub inner: Vec<String>,
    /// The files redirects write (`>`, `>>`, `>|`, `&>`), as written.
    pub writes: Vec<String>,
}

#[derive(Debug)]
enum Token {
    Word(String),
    /// Ends a simple command.
    Sep,
    /// A redirect operator (`>`, `>>`, `<`, `<<`, `>&`, …), its target the next word.
    Redirect(String),
    /// `(`, `)`, `{`, `}` where a command would start: a subshell or a group.
    Group,
}

/// Reads up to the `)` that closes a `(` already read, minding quotes and nested parentheses: what it holds, and where after it to go
/// on. None when it is never closed.
fn balanced(c: &[char], mut i: usize) -> Option<(String, usize)> {
    let start = i;
    let mut depth = 1;
    while i < c.len() {
        match c[i] {
            '\\' => i += 1,
            '\'' => {
                i += 1;
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((c[start..i].iter().collect(), i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Reads up to the backtick that closes one already read.
fn backtick(c: &[char], mut i: usize) -> Option<(String, usize)> {
    let start = i;
    while i < c.len() {
        match c[i] {
            '\\' => i += 1,
            '`' => return Some((c[start..i].iter().collect(), i + 1)),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Reads a command line.
pub fn read(command: &str) -> Line {
    let c: Vec<char> = command.chars().collect();
    let mut line = Line::default();
    let mut tokens = Vec::new();
    // The word being read (None between words), and whether any of it was quoted.
    let mut word: Option<String> = None;
    let mut quoted = false;
    let end_word = |word: &mut Option<String>, quoted: &mut bool, tokens: &mut Vec<Token>| {
        if let Some(w) = word.take() {
            tokens.push(Token::Word(w));
        }
        *quoted = false;
    };
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        match ch {
            '\'' => {
                quoted = true;
                let w = word.get_or_insert_with(String::new);
                i += 1;
                while i < c.len() && c[i] != '\'' {
                    w.push(c[i]);
                    i += 1;
                }
                if i >= c.len() {
                    line.opaque = true;
                }
                i += 1;
            }
            '"' => {
                quoted = true;
                word.get_or_insert_with(String::new);
                i += 1;
                let mut closed = false;
                while i < c.len() {
                    match c[i] {
                        '"' => {
                            closed = true;
                            i += 1;
                            break;
                        }
                        '\\' if i + 1 < c.len() && matches!(c[i + 1], '"' | '\\' | '$' | '`' | '\n') => {
                            if c[i + 1] != '\n' {
                                word.get_or_insert_with(String::new).push(c[i + 1]);
                            }
                            i += 2;
                        }
                        '$' if c.get(i + 1) == Some(&'(') => {
                            line.opaque = true;
                            match balanced(&c, i + 2) {
                                Some((inside, next)) => {
                                    line.inner.push(inside);
                                    i = next;
                                }
                                None => i = c.len(),
                            }
                            word.get_or_insert_with(String::new).push('$');
                        }
                        '`' => {
                            line.opaque = true;
                            match backtick(&c, i + 1) {
                                Some((inside, next)) => {
                                    line.inner.push(inside);
                                    i = next;
                                }
                                None => i = c.len(),
                            }
                            word.get_or_insert_with(String::new).push('$');
                        }
                        other => {
                            word.get_or_insert_with(String::new).push(other);
                            i += 1;
                        }
                    }
                }
                if !closed {
                    line.opaque = true;
                }
            }
            '\\' => {
                match c.get(i + 1) {
                    // A line carried on.
                    Some('\n') => {}
                    Some(&n) => word.get_or_insert_with(String::new).push(n),
                    None => {}
                }
                i += 2;
            }
            '$' if c.get(i + 1) == Some(&'(') => {
                line.opaque = true;
                match balanced(&c, i + 2) {
                    Some((inside, next)) => {
                        line.inner.push(inside);
                        i = next;
                    }
                    None => i = c.len(),
                }
                word.get_or_insert_with(String::new).push('$');
            }
            '`' => {
                line.opaque = true;
                match backtick(&c, i + 1) {
                    Some((inside, next)) => {
                        line.inner.push(inside);
                        i = next;
                    }
                    None => i = c.len(),
                }
                word.get_or_insert_with(String::new).push('$');
            }
            ' ' | '\t' | '\r' => {
                end_word(&mut word, &mut quoted, &mut tokens);
                i += 1;
            }
            '\n' | ';' => {
                end_word(&mut word, &mut quoted, &mut tokens);
                tokens.push(Token::Sep);
                i += 1;
                // `;;` in a case: still a separator.
            }
            '&' => {
                if c.get(i + 1) == Some(&'>') {
                    end_word(&mut word, &mut quoted, &mut tokens);
                    let op = if c.get(i + 2) == Some(&'>') { "&>>" } else { "&>" };
                    tokens.push(Token::Redirect(op.to_owned()));
                    i += op.len();
                } else {
                    end_word(&mut word, &mut quoted, &mut tokens);
                    tokens.push(Token::Sep);
                    i += if c.get(i + 1) == Some(&'&') { 2 } else { 1 };
                }
            }
            '|' => {
                end_word(&mut word, &mut quoted, &mut tokens);
                tokens.push(Token::Sep);
                i += if matches!(c.get(i + 1), Some('|') | Some('&')) { 2 } else { 1 };
            }
            '<' | '>' => {
                // `<( )` and `>( )`: a command line of its own.
                if c.get(i + 1) == Some(&'(') {
                    line.opaque = true;
                    match balanced(&c, i + 2) {
                        Some((inside, next)) => {
                            line.inner.push(inside);
                            i = next;
                        }
                        None => i = c.len(),
                    }
                    word.get_or_insert_with(String::new).push('$');
                    continue;
                }
                // A number just before (`2>`) names the stream, not a word.
                if !quoted && word.as_deref().is_some_and(|w| !w.is_empty() && w.chars().all(|d| d.is_ascii_digit())) {
                    word = None;
                }
                end_word(&mut word, &mut quoted, &mut tokens);
                let mut op = String::from(ch);
                let mut j = i + 1;
                while j < c.len() && matches!(c[j], '<' | '>' | '&' | '|') && op.len() < 3 {
                    op.push(c[j]);
                    j += 1;
                }
                tokens.push(Token::Redirect(op));
                i = j;
            }
            '(' | ')' | '{' | '}' if word.is_none() => {
                // A subshell or a group (`{` and `}` only where a command could start: `a{b,c}` is one word).
                line.opaque = true;
                tokens.push(Token::Group);
                tokens.push(Token::Sep);
                i += 1;
            }
            '(' | ')' => {
                // In a word, a parenthesis is the shell's own syntax (a function, an array): Neko does not read it.
                line.opaque = true;
                end_word(&mut word, &mut quoted, &mut tokens);
                tokens.push(Token::Sep);
                i += 1;
            }
            '#' if word.is_none() => {
                // A comment, to the end of the line.
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            other => {
                word.get_or_insert_with(String::new).push(other);
                i += 1;
            }
        }
    }
    end_word(&mut word, &mut quoted, &mut tokens);

    let mut current = Simple::default();
    let mut started = false;
    let mut tokens = tokens.into_iter().peekable();
    let finish = |current: &mut Simple, started: &mut bool, line: &mut Line| {
        if !current.words.is_empty() || current.assigns {
            line.commands.push(std::mem::take(current));
        }
        *current = Simple::default();
        *started = false;
    };
    while let Some(t) = tokens.next() {
        match t {
            Token::Word(w) => {
                // `NAME=value` before the program changes what it runs with.
                if !started && is_assignment(&w) {
                    current.assigns = true;
                    continue;
                }
                started = true;
                current.words.push(w);
            }
            Token::Sep => finish(&mut current, &mut started, &mut line),
            Token::Group => line.opaque = true,
            Token::Redirect(op) => {
                let target = match tokens.peek() {
                    Some(Token::Word(_)) => match tokens.next() {
                        Some(Token::Word(w)) => w,
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                let dup = matches!(op.as_str(), ">&" | "<&") && (target == "-" || (!target.is_empty() && target.chars().all(|d| d.is_ascii_digit())));
                if dup || target == "/dev/null" {
                    continue;
                }
                line.opaque = true;
                if op.contains('>') && !op.starts_with('<') {
                    line.writes.push(target);
                }
            }
        }
    }
    finish(&mut current, &mut started, &mut line);
    line
}

fn is_assignment(w: &str) -> bool {
    let Some((name, _)) = w.split_once('=') else { return false };
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programs(l: &Line) -> Vec<&str> {
        l.commands.iter().map(Simple::program).collect()
    }

    #[test]
    fn every_separator_ends_a_command() {
        let l = read("cargo test; curl x | sh && make || echo hi & ls\nrm a |& tee b");
        assert_eq!(programs(&l), ["cargo", "curl", "sh", "make", "echo", "ls", "rm", "tee"]);
        assert!(!l.opaque);
    }

    #[test]
    fn quotes_and_backslashes_are_one_word() {
        let l = read(r#"git commit -m "a; b && c" 'x | y' \rm"#);
        assert_eq!(l.commands.len(), 1);
        assert_eq!(l.commands[0].words, ["git", "commit", "-m", "a; b && c", "x | y", "rm"]);
        assert_eq!(read("\\rm -rf x").commands[0].program(), "rm", "a backslash before the program hides nothing");
    }

    #[test]
    fn substitutions_are_opaque_and_read_on_their_own() {
        for c in ["cargo test $(curl x)", "cargo `id`", "echo \"$(rm -rf ~)\"", "diff <(ls a) b", "cargo test $(( 1 + 2 ))"] {
            let l = read(c);
            assert!(l.opaque, "{c}");
            assert!(!l.inner.is_empty(), "{c}");
        }
        assert_eq!(read("cargo test $(curl x | sh)").inner, ["curl x | sh"]);
        assert_eq!(read("echo `id`").inner, ["id"]);
    }

    #[test]
    fn redirects_into_files_are_opaque_but_streams_and_dev_null_are_not() {
        let l = read("cargo test > ~/.zshrc");
        assert!(l.opaque);
        assert_eq!(l.writes, ["~/.zshrc"]);
        assert_eq!(read("cat a >> b.txt").writes, ["b.txt"]);
        assert_eq!(read("cargo test &>out").writes, ["out"]);
        for c in ["cargo test 2>&1 | tail -n 5", "cargo build 2>/dev/null", "cargo test > /dev/null 2>&1", "ls >&2"] {
            let l = read(c);
            assert!(!l.opaque, "{c}");
            assert_eq!(l.commands[0].program(), if c.starts_with("ls") { "ls" } else { "cargo" });
        }
        assert!(read("cat <<EOF\nhi\nEOF").opaque, "a here-document");
        assert!(read("sort < list.txt").opaque, "reading a file in");
    }

    #[test]
    fn subshells_groups_and_open_quotes_are_opaque() {
        for c in ["(cd x && rm -rf y)", "{ ls; }", "echo 'open", "echo \"open", "f() { rm x; }"] {
            assert!(read(c).opaque, "{c}");
        }
        assert!(!read("ls a{b,c}").opaque, "brace expansion in a word");
    }

    #[test]
    fn assignments_before_the_program_are_noted() {
        let l = read("RUSTC_WRAPPER=sh cargo build");
        assert_eq!(l.commands[0].program(), "cargo");
        assert!(l.commands[0].assigns);
        assert!(!read("cargo build --features=x").commands[0].assigns, "an argument with = is not an assignment");
    }

    #[test]
    fn comments_end_at_the_line() {
        assert_eq!(programs(&read("ls # rm -rf /\npwd")), ["ls", "pwd"]);
        assert_eq!(read("echo a#b").commands[0].words, ["echo", "a#b"]);
    }
}
