//! The tools the browser plugin gives a cat's runs (through Neko's own MCP server, `mcp__neko__browser_*`), and the words they say.

use serde_json::{Value, json};

/// The names, in the order they are listed.
pub const NAMES: &[&str] = &["browser_open", "browser_read", "browser_click", "browser_type", "browser_screenshot"];

/// Whether `tool` is one of the browser's.
pub fn is_browser(tool: &str) -> bool {
    NAMES.contains(&tool)
}

/// What a password field answers: the model never types there.
pub const PASSWORD_WORDS: &str = "That is a password or secret field. You never type into one. Stop here and tell the person: open this cat's Browser tab, press Take over, sign in themselves, then press I'm done. Their sign-in stays in this cat's browser.";

/// What is said while the person has the browser.
pub const TAKEN_WORDS: &str = "The person has taken over this cat's browser to sign in or look around. Do not use it now. Wait: they press I'm done in the Browser tab when it is yours again.";

/// The tools, as MCP lists them.
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "browser_open",
            "description": "Opens a web address in this cat's own browser (its sign-ins are kept between runs) and waits for the page to load. Only http and https. \
Under \"Ask before risky steps\" the person is asked before a site is opened. If the page redirects to another site, or a click leads to one, that site has to be opened with this tool first.",
            "inputSchema": {"type": "object", "properties": {"url": {"type": "string", "description": "The address, such as https://example.com/docs."}}, "required": ["url"], "additionalProperties": false}
        }),
        json!({
            "name": "browser_read",
            "description": "Reads the page now open: its text, and its links, buttons and fields, each with a selector to pass to browser_click or browser_type. \
Nothing typed into a field is ever returned.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }),
        json!({
            "name": "browser_click",
            "description": "Clicks a link, a button or anything else on the page: give a CSS selector (from browser_read) or the text shown on it. \
A click that would leave for another site is undone and said: open that site with browser_open.",
            "inputSchema": {"type": "object", "properties": {
                "selector": {"type": "string", "description": "A CSS selector, such as #save or a[href=\"/pricing\"]."},
                "text": {"type": "string", "description": "The words on the link or button, when there is no selector."}
            }, "additionalProperties": false}
        }),
        json!({
            "name": "browser_type",
            "description": "Types text into a field, replacing what is there, and presses Return when submit is true. Give the field's CSS selector (from browser_read) or its label. \
Never into a password or secret field: that is refused and the person signs in themselves (Take over in the Browser tab).",
            "inputSchema": {"type": "object", "properties": {
                "selector": {"type": "string", "description": "The field's CSS selector."},
                "field": {"type": "string", "description": "The field's label, placeholder or name, when there is no selector."},
                "text": {"type": "string", "description": "What to type."},
                "submit": {"type": "boolean", "description": "Press Return after typing. Default false."}
            }, "required": ["text"], "additionalProperties": false}
        }),
        json!({
            "name": "browser_screenshot",
            "description": "A picture of the page as it looks now. The person sees the same picture in this cat's Browser tab.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_has_a_tool_and_a_description_in_order() {
        let t = tools();
        let names: Vec<&str> = t.iter().filter_map(|x| x["name"].as_str()).collect();
        assert_eq!(names, NAMES);
        assert!(t.iter().all(|x| x["description"].as_str().is_some_and(|d| d.len() > 20) && x["inputSchema"]["type"] == "object"));
        assert!(!is_browser("start_subagent"));
    }

    #[test]
    fn the_words_use_the_words_for_people() {
        let all = format!("{PASSWORD_WORDS}{TAKEN_WORDS}{}", serde_json::to_string(&tools()).unwrap());
        for bad in ["Cattain", "captain", "crew"] {
            assert!(!all.contains(bad), "{bad}");
        }
    }
}
