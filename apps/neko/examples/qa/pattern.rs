//! The rig's `matches`: a small pattern language, written here so the rig needs no new dependency (docs/knowledge/qa.md).
//!
//! `.` any character; `[abc]`, `[a-z]`, `[^…]` a class; `\d \w \s` (and `\D \W \S`) digits, word characters, white space; `\` before
//! any other character takes it as it is; `*`, `+`, `?`, `{n}`, `{n,}`, `{n,m}` repeat what comes before (greedy); `^` and `$` the
//! start and end; `(…)` a group and `a|b` either, inside a group or at the top. `(?i)` at the very start ignores case. A pattern is
//! found anywhere in the text unless it is anchored.

#[derive(Clone, Debug)]
enum Node {
    Char(char),
    Any,
    Class { not: bool, ranges: Vec<(char, char)>, named: Vec<char> },
    Start,
    End,
    Group(Vec<Vec<Node>>),
    Repeat { node: Box<Node>, min: usize, max: usize },
}

/// A compiled pattern.
#[derive(Clone, Debug)]
pub struct Pattern {
    alts: Vec<Vec<Node>>,
    fold: bool,
}

impl Pattern {
    pub fn new(src: &str) -> Result<Pattern, String> {
        let (fold, body) = match src.strip_prefix("(?i)") {
            Some(rest) => (true, rest),
            None => (false, src),
        };
        let chars: Vec<char> = body.chars().collect();
        let mut at = 0;
        let alts = alternatives(&chars, &mut at, src)?;
        if at < chars.len() {
            return Err(format!("the pattern {src:?} has a `)` with no `(`"));
        }
        Ok(Pattern { alts, fold })
    }

    /// Whether the pattern is found in `text`.
    pub fn found(&self, text: &str) -> bool {
        let s: Vec<char> = text.chars().collect();
        (0..=s.len()).any(|p| self.alts.iter().any(|seq| seq_at(seq, 0, &s, p, self.fold, &|_| true)))
    }
}

fn alternatives(c: &[char], at: &mut usize, src: &str) -> Result<Vec<Vec<Node>>, String> {
    let mut alts = vec![Vec::new()];
    while *at < c.len() {
        let ch = c[*at];
        match ch {
            ')' => break,
            '|' => {
                *at += 1;
                alts.push(Vec::new());
                continue;
            }
            '*' | '+' | '?' | '{' => {
                let seq = alts.last_mut().ok_or("no sequence")?;
                let Some(last) = seq.pop() else { return Err(format!("the pattern {src:?} repeats nothing at {}", *at)) };
                let (min, max) = repeat(c, at, src)?;
                seq.push(Node::Repeat { node: Box::new(last), min, max });
                continue;
            }
            _ => {}
        }
        *at += 1;
        let node = match ch {
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '(' => {
                let inner = alternatives(c, at, src)?;
                if c.get(*at) != Some(&')') {
                    return Err(format!("the pattern {src:?} has a `(` with no `)`"));
                }
                *at += 1;
                Node::Group(inner)
            }
            '[' => class(c, at, src)?,
            '\\' => {
                let e = *c.get(*at).ok_or(format!("the pattern {src:?} ends with `\\`"))?;
                *at += 1;
                escape(e)
            }
            other => Node::Char(other),
        };
        alts.last_mut().ok_or("no sequence")?.push(node);
    }
    Ok(alts)
}

fn repeat(c: &[char], at: &mut usize, src: &str) -> Result<(usize, usize), String> {
    let ch = c[*at];
    *at += 1;
    Ok(match ch {
        '*' => (0, usize::MAX),
        '+' => (1, usize::MAX),
        '?' => (0, 1),
        _ => {
            let close = c[*at..].iter().position(|x| *x == '}').ok_or(format!("the pattern {src:?} has a `{{` with no `}}`"))? + *at;
            let inside: String = c[*at..close].iter().collect();
            *at = close + 1;
            let num = |s: &str| s.trim().parse::<usize>().map_err(|_| format!("the pattern {src:?} has a bad repeat {{{inside}}}"));
            match inside.split_once(',') {
                None => {
                    let n = num(&inside)?;
                    (n, n)
                }
                Some((a, "")) => (num(a)?, usize::MAX),
                Some((a, b)) => (num(a)?, num(b)?),
            }
        }
    })
}

fn escape(e: char) -> Node {
    match e {
        'd' | 'w' | 's' => Node::Class { not: false, ranges: Vec::new(), named: vec![e] },
        'D' | 'W' | 'S' => Node::Class { not: true, ranges: Vec::new(), named: vec![e.to_ascii_lowercase()] },
        other => Node::Char(other),
    }
}

fn class(c: &[char], at: &mut usize, src: &str) -> Result<Node, String> {
    let mut not = false;
    if c.get(*at) == Some(&'^') {
        not = true;
        *at += 1;
    }
    let (mut ranges, mut named) = (Vec::new(), Vec::new());
    let mut first = true;
    loop {
        let ch = *c.get(*at).ok_or(format!("the pattern {src:?} has a `[` with no `]`"))?;
        *at += 1;
        if ch == ']' && !first {
            break;
        }
        first = false;
        let lo = if ch == '\\' {
            let e = *c.get(*at).ok_or(format!("the pattern {src:?} ends inside a class"))?;
            *at += 1;
            if matches!(e, 'd' | 'w' | 's') {
                named.push(e);
                continue;
            }
            e
        } else {
            ch
        };
        if c.get(*at) == Some(&'-') && c.get(*at + 1).is_some_and(|x| *x != ']') {
            let hi = c[*at + 1];
            *at += 2;
            ranges.push((lo, hi));
        } else {
            ranges.push((lo, lo));
        }
    }
    Ok(Node::Class { not, ranges, named })
}

fn same(a: char, b: char, fold: bool) -> bool {
    a == b || (fold && a.to_lowercase().eq(b.to_lowercase()))
}

fn in_class(ch: char, not: bool, ranges: &[(char, char)], named: &[char], fold: bool) -> bool {
    let hit = |x: char| {
        ranges.iter().any(|(lo, hi)| *lo <= x && x <= *hi)
            || named.iter().any(|n| match n {
                'd' => x.is_ascii_digit(),
                'w' => x.is_alphanumeric() || x == '_',
                _ => x.is_whitespace(),
            })
    };
    let found = hit(ch) || (fold && (ch.to_lowercase().any(&hit) || ch.to_uppercase().any(&hit)));
    found != not
}

fn seq_at(seq: &[Node], i: usize, s: &[char], p: usize, fold: bool, k: &dyn Fn(usize) -> bool) -> bool {
    let Some(node) = seq.get(i) else { return k(p) };
    let next = |q: usize| seq_at(seq, i + 1, s, q, fold, k);
    match node {
        Node::Repeat { node, min, max } => rep(node, *min, *max, 0, s, p, fold, &next),
        other => one(other, s, p, fold, &next),
    }
}

#[allow(clippy::too_many_arguments)]
fn rep(node: &Node, min: usize, max: usize, n: usize, s: &[char], p: usize, fold: bool, k: &dyn Fn(usize) -> bool) -> bool {
    if n < max && one(node, s, p, fold, &|q| q != p && rep(node, min, max, n + 1, s, q, fold, k)) {
        return true;
    }
    n >= min && k(p)
}

fn one(node: &Node, s: &[char], p: usize, fold: bool, k: &dyn Fn(usize) -> bool) -> bool {
    match node {
        Node::Char(c) => p < s.len() && same(s[p], *c, fold) && k(p + 1),
        Node::Any => p < s.len() && k(p + 1),
        Node::Class { not, ranges, named } => p < s.len() && in_class(s[p], *not, ranges, named, fold) && k(p + 1),
        Node::Start => p == 0 && k(p),
        Node::End => p == s.len() && k(p),
        Node::Group(alts) => alts.iter().any(|seq| seq_at(seq, 0, s, p, fold, k)),
        Node::Repeat { node, min, max } => rep(node, *min, *max, 0, s, p, fold, k),
    }
}
