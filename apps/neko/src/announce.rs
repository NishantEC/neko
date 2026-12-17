//! What the window says to assistive technology: a queue, drained once a frame into one announcement.
//!
//! Before, one slot held the next words and each change overwrote it, so "Fix login needs you" was lost when "Tidy the Downloads is
//! done" arrived in the same batch. Now every line waits its turn: what needs the person (assertive) goes first, several of them
//! become one line ("2 threads are waiting for you: Fix login, Rename the button"), and the polite lines follow in the order they came.

use crate::state::App;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    words: String,
    urgent: bool,
    /// The thread's title, when the line says a thread needs the person (merged with others of its kind).
    needs: Option<String>,
}

/// The lines waiting for the next frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    lines: Vec<Line>,
}

/// The words as a sentence: ending in a full stop unless they end in one already (or a question or exclamation mark).
fn sentence(w: &str) -> String {
    let w = w.trim();
    if w.ends_with(['.', '?', '!', ':']) { w.to_owned() } else { format!("{w}.") }
}

impl Queue {
    pub fn push(&mut self, words: impl Into<String>, urgent: bool) {
        let words = words.into();
        if words.trim().is_empty() || self.lines.iter().any(|l| l.words == words) {
            return;
        }
        self.lines.push(Line { words, urgent, needs: None });
    }

    /// A thread that needs the person: urgent, and merged with the others of this frame.
    pub fn push_needs(&mut self, title: impl Into<String>, words: impl Into<String>) {
        let title = title.into();
        if self.lines.iter().any(|l| l.needs.as_deref() == Some(title.as_str())) {
            return;
        }
        self.lines.push(Line { words: words.into(), urgent: true, needs: Some(title) });
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Everything waiting, as one announcement: the words, and whether it interrupts (anything urgent in it does).
    pub fn take(&mut self) -> Option<(String, bool)> {
        let lines = std::mem::take(&mut self.lines);
        if lines.is_empty() {
            return None;
        }
        let needs: Vec<&Line> = lines.iter().filter(|l| l.needs.is_some()).collect();
        let mut out: Vec<String> = Vec::new();
        match needs.len() {
            0 => {}
            1 => out.push(sentence(&needs[0].words)),
            n => out.push(sentence(&format!("{n} threads are waiting for you: {}", needs.iter().filter_map(|l| l.needs.clone()).collect::<Vec<_>>().join(", ")))),
        }
        out.extend(lines.iter().filter(|l| l.urgent && l.needs.is_none()).map(|l| sentence(&l.words)));
        out.extend(lines.iter().filter(|l| !l.urgent).map(|l| sentence(&l.words)));
        Some((out.join(" "), lines.iter().any(|l| l.urgent)))
    }
}

impl App {
    /// Says `words` to assistive technology at the next frame; `urgent` interrupts what it is reading.
    pub fn say(&mut self, words: impl Into<String>, urgent: bool) {
        self.announce.push(words, urgent);
    }

    /// What to announce this frame (the window's `poll` hands it to Rune), and empties the queue.
    pub fn take_announcement(&mut self) -> Option<(String, bool)> {
        self.announce.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_needs_the_person_goes_first_and_merges() {
        let mut q = Queue::default();
        q.push("Tidy the Downloads is done", false);
        q.push_needs("Fix login", "Fix login is waiting for you");
        assert_eq!(q.take(), Some(("Fix login is waiting for you. Tidy the Downloads is done.".to_owned(), true)));
        assert_eq!(q.take(), None, "drained");
        q.push_needs("Fix login", "Fix login is waiting for you");
        q.push_needs("Rename the button", "Rename the button has a question for you");
        q.push("That was already answered.", false);
        assert_eq!(q.take(), Some(("2 threads are waiting for you: Fix login, Rename the button. That was already answered.".to_owned(), true)));
        q.push("Archived", false);
        q.push("Archived", false);
        assert_eq!(q.take(), Some(("Archived.".to_owned(), false)), "the same words once, politely");
    }
}
