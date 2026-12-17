//! Words every screen and the daemon share (docs/knowledge/cats.md, "Glossary"): counts that agree with their noun, the words the
//! person never reads, and a thread's id swapped for its title in text an agent wrote.

/// `n` and the noun that agrees with it: "1 thread", "2 threads", "0 threads".
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The words that never reach the person (the owner's words, 2026-11-29): Neko's older names for a cat, its clowder and a kitten, and
/// a thread's raw id. Case does not matter; "crew" counts only as a word of its own.
pub const BANNED: &[&str] = &["cattain", "captain", "crew", "subagent", "task_…"];

/// The first banned word in `text`, as [`BANNED`] names it, or None.
pub fn banned(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("cattain") {
        return Some("cattain");
    }
    if lower.contains("captain") {
        return Some("captain");
    }
    if lower.contains("subagent") {
        return Some("subagent");
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    for (i, _) in lower.match_indices("crew") {
        let before = lower[..i].chars().next_back();
        let rest = &lower[i + 4..];
        let after = rest.strip_prefix('s').unwrap_or(rest).chars().next();
        if !before.is_some_and(is_word) && !after.is_some_and(is_word) {
            return Some("crew");
        }
    }
    if !task_ids(text).is_empty() {
        return Some("task_…");
    }
    None
}

/// The length of a thread's id: `task_` and 26 capitals and digits.
const ID_DIGITS: usize = 26;

/// Where `text` holds a thread's id (`task_` and 26 capitals and digits, as the daemon makes them), as byte ranges.
pub fn task_ids(text: &str) -> Vec<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for (i, _) in text.match_indices("task_") {
        let start = i + 5;
        let digits = bytes[start..].iter().take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit()).count();
        if digits == ID_DIGITS && !bytes.get(start + digits).is_some_and(|b| b.is_ascii_alphanumeric()) && !(i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')) {
            found.push(i..start + digits);
        }
    }
    found
}

/// `text` with each thread id in it replaced by what `title` says of it (the thread's title in quotes, when it is known), else by
/// "a thread": an agent's words quoted to the person never show an id.
pub fn without_task_ids(text: &str, title: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for r in task_ids(text) {
        out.push_str(&text[at..r.start]);
        match title(&text[r.clone()]) {
            Some(t) => out.push_str(&format!("\u{201C}{t}\u{201D}")),
            None => out.push_str("a thread"),
        }
        at = r.end;
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_agree_with_their_noun() {
        assert_eq!(plural(1, "thread", "threads"), "1 thread");
        assert_eq!(plural(2, "waiting for you", "waiting for you"), "2 waiting for you");
        assert_eq!(plural(0, "kitten", "kittens"), "0 kittens");
    }

    #[test]
    fn the_banned_words_are_found_and_nothing_else() {
        assert_eq!(banned("New Cattain…"), Some("cattain"));
        assert_eq!(banned("Subagent 1 is running"), Some("subagent"));
        assert_eq!(banned("Fix login (miso's crew)"), Some("crew"));
        assert_eq!(banned("Crews"), Some("crew"));
        assert_eq!(banned("Started task_01M8H91A9PQBH5PQ7M4TN2CX71 for you"), Some("task_…"));
        for fine in ["miso's clowder", "screwdriver", "Kitten 1", "crewmate", "task_view", "the task_ list", "task_01M8H91A9PQBH5PQ7M4TN2CX7"] {
            assert_eq!(banned(fine), None, "{fine}");
        }
    }

    #[test]
    fn an_id_in_an_agents_words_reads_as_the_threads_title() {
        let t = |id: &str| (id == "task_01M8H91A9PQBH5PQ7M4TN2CX71").then(|| "Say ready".to_owned());
        assert_eq!(without_task_ids("- Started (task_01M8H91A9PQBH5PQ7M4TN2CX71).", t), "- Started (\u{201C}Say ready\u{201D}).");
        assert_eq!(without_task_ids("see task_01M8H91A9PQBH5PQ7M4TN2CX72", t), "see a thread");
        assert_eq!(without_task_ids("nothing here", t), "nothing here");
    }
}
