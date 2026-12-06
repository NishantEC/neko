//! The scripts run in a page (`Runtime.evaluate`), as strings. Each begins with a marker comment, `/*neko:KIND {args}*/`, that does
//! nothing in a browser and tells the fake CDP server ([`crate::fake`]) which question it is being asked and with what.
//!
//! Two rules the scripts keep:
//! - **No value is ever read out of a field.** A page's text is what is shown; a field's typed value, a password above all, never
//!   leaves the page.
//! - **A password field is recognised here and refused** ([`IS_PASSWORD`]): the model does not type into it, the person takes over.

use serde_json::{Value, json};

/// The marker comment for `kind` and its JSON `args` (any `*/` in the JSON is escaped so the comment cannot end early).
fn marker(kind: &str, args: &Value) -> String {
    format!("/*neko:{kind} {}*/", args.to_string().replace("*/", "*\\/"))
}

/// Whether a field is one the model must not type into: a password, a code sent to the person, a card's secret number. By type, by
/// the `autocomplete` hint and by what its name, id, label or placeholder says.
pub const IS_PASSWORD: &str = r#"const isPassword = (e) => {
  const t = (e.type || '').toLowerCase();
  if (t === 'password') return true;
  const ac = (e.getAttribute('autocomplete') || '').toLowerCase();
  if (/current-password|new-password|one-time-code/.test(ac)) return true;
  if (t === 'checkbox' || t === 'radio' || t === 'button' || t === 'submit') return false;
  const hint = [e.name, e.id, e.getAttribute('aria-label'), e.placeholder].join(' ').toLowerCase();
  return /(^|[^a-z])(pass(word|wd|code)?|pwd|pin|secret|cvv|cvc|otp)([^a-z]|$)/.test(hint);
};"#;

/// What an element says about itself, never a typed value: the words on a link or a button (a button input's own value is its
/// words), else for a field its `aria-label`, its `<label>`, its placeholder, its name. A text field's value is never used: a real
/// Chrome showed the first version giving what had just been typed into a field as that field's label.
pub const WORDS: &str = r#"const words = (e) => {
  const t = (e.type || '').toLowerCase();
  const button = /^(button|submit|reset)$/.test(t) ? e.value : '';
  const field = /^(input|textarea|select)$/i.test(e.tagName) && !button;
  const lab = e.labels && e.labels[0] ? e.labels[0].innerText : '';
  return ((field ? '' : (e.innerText || button)) || e.getAttribute('aria-label') || lab || e.placeholder || e.name || '') + '';
};"#;

/// Finds the element a call names: by CSS selector, else by the words on it (a link, a button) or, for typing, by a field's label.
const FIND: &str = r#"const find = (a) => {
  if (a.selector) { try { return document.querySelector(a.selector); } catch (e) { return null; } }
  const want = (a.text || '').trim().toLowerCase();
  if (!want) return null;
  if (a.field) {
    const fields = Array.from(document.querySelectorAll('input,textarea,select'));
    const named = (e) => [e.placeholder, e.name, e.id, e.getAttribute('aria-label'), (e.labels && e.labels[0] ? e.labels[0].innerText : '')].join(' ').toLowerCase();
    return fields.find((e) => named(e).includes(want)) || null;
  }
  const c = Array.from(document.querySelectorAll('a,button,input[type=submit],input[type=button],[role=button],[role=link],summary'));
  return c.find((e) => words(e).trim().toLowerCase() === want) || c.find((e) => words(e).toLowerCase().includes(want)) || null;
};"#;

/// What the model reads: the page's address and title, its text, and its fields, links and buttons with a selector for each.
pub fn read(max_chars: usize) -> String {
    format!(
        r#"{} (function(max) {{
  {IS_PASSWORD}
  {WORDS}
  const shown = (e) => {{ const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; }};
  const path = (e) => {{
    if (e.id) return '#' + CSS.escape(e.id);
    const n = e.getAttribute('name');
    if (n) return e.tagName.toLowerCase() + '[name="' + n.replace(/"/g, '\\"') + '"]';
    const p = []; let c = e;
    while (c && c.nodeType === 1 && c !== document.body && p.length < 6) {{
      let i = 1, s = c; while ((s = s.previousElementSibling)) if (s.tagName === c.tagName) i++;
      p.unshift(c.tagName.toLowerCase() + ':nth-of-type(' + i + ')'); c = c.parentElement;
    }}
    return 'body > ' + p.join(' > ');
  }};
  const label = (e) => words(e).trim().replace(/\s+/g, ' ').slice(0, 80);
  const els = Array.from(document.querySelectorAll('a[href],button,input,textarea,select,[role=button]')).filter(shown).slice(0, 60).map((e) => {{
    const o = {{ selector: path(e), tag: e.tagName.toLowerCase(), kind: (e.type || '').toLowerCase(), label: e.type === 'password' ? '' : label(e) }};
    if (e.href) o.href = e.href;
    if (isPassword(e)) o.password = true;
    return o;
  }});
  const text = (document.body ? document.body.innerText : '').replace(/\n{{3,}}/g, '\n\n').trim();
  return {{ url: location.href, title: document.title, text: text.slice(0, max), truncated: text.length > max, elements: els }};
}})({max_chars})"#,
        marker("read", &json!({"max": max_chars}))
    )
}

/// The pick script's body: every element in view with a selector that matches it alone, its text, role, name and visible box. It has
/// two holes to be filled, `__PASSWORD__` and `__WORDS__`, and takes the most elements to return. No value is read out of a field.
const PICK: &str = r#"(function(max) {
  __PASSWORD__
  __WORDS__
  const vw = innerWidth, vh = innerHeight;
  const esc = (s) => CSS.escape(s);
  const clean = (s, n) => ((s || '') + '').replace(/\s+/g, ' ').trim().slice(0, n);
  const goodClass = (k) => /^[A-Za-z_][\w-]{0,30}$/.test(k);
  const unique = (sel, e) => { try { const l = document.querySelectorAll(sel); return l.length === 1 && l[0] === e; } catch (x) { return false; } };
  const selector = (e) => {
    if (e.id && unique('#' + esc(e.id), e)) return '#' + esc(e.id);
    const parts = []; let c = e;
    while (c && c.nodeType === 1 && c !== document.documentElement) {
      if (c !== e && c.id && unique('#' + esc(c.id), c)) { parts.unshift('#' + esc(c.id)); break; }
      let seg = c.tagName.toLowerCase();
      const cls = Array.from(c.classList).filter(goodClass).slice(0, 2);
      seg += cls.map((k) => '.' + esc(k)).join('');
      const p = c.parentElement;
      if (p) {
        const byTag = Array.from(p.children).filter((s) => s.tagName === c.tagName);
        const alike = byTag.filter((s) => cls.every((k) => s.classList.contains(k)));
        if (alike.length > 1) seg += ':nth-of-type(' + (byTag.indexOf(c) + 1) + ')';
      }
      parts.unshift(seg);
      const sel = parts.join(' > ');
      if (unique(sel, e)) return sel;
      c = p;
    }
    return parts.join(' > ');
  };
  const short = (e) => {
    const t = e.tagName.toLowerCase();
    if (e.id) return t + '#' + e.id;
    const k = Array.from(e.classList).find(goodClass);
    if (k) return t + '.' + k;
    const n = e.getAttribute('name');
    return n ? t + '[name=' + n + ']' : t;
  };
  const implied = { button: 'button', select: 'combobox', textarea: 'textbox', img: 'img', nav: 'navigation', main: 'main', header: 'banner', footer: 'contentinfo', form: 'form', ul: 'list', ol: 'list', li: 'listitem', table: 'table', summary: 'button', dialog: 'dialog', aside: 'complementary', section: 'region', article: 'article' };
  const inputRoles = { button: 'button', submit: 'button', reset: 'button', checkbox: 'checkbox', radio: 'radio', range: 'slider', search: 'searchbox', email: 'textbox', tel: 'textbox', url: 'textbox', text: 'textbox', number: 'spinbutton', password: 'textbox' };
  const roleOf = (e) => {
    const r = e.getAttribute('role');
    if (r) return r.split(/\s+/)[0];
    const t = e.tagName.toLowerCase();
    if (t === 'a') return e.hasAttribute('href') ? 'link' : '';
    if (t === 'input') return inputRoles[(e.type || 'text').toLowerCase()] || '';
    if (/^h[1-6]$/.test(t)) return 'heading';
    return implied[t] || '';
  };
  const isField = (e) => /^(input|textarea|select)$/i.test(e.tagName);
  const nameOf = (e, role) => {
    if (isPassword(e)) return '';
    const a = e.getAttribute('aria-label');
    if (a) return clean(a, 100);
    if (!/^(button|link|heading|menuitem|tab|option|checkbox|radio|switch|listitem|cell|img|textbox|searchbox|combobox|slider|spinbutton)$/.test(role)) return '';
    const by = (e.getAttribute('aria-labelledby') || '').split(/\s+/).map((i) => document.getElementById(i)).filter(Boolean).map((n) => n.innerText).join(' ');
    if (by.trim()) return clean(by, 100);
    return clean(words(e) || e.alt || e.title, 100);
  };
  const textOf = (e) => (isField(e) || e.getElementsByTagName('*').length > 60) ? '' : clean(e.innerText, 200);
  const out = [];
  const all = document.body ? document.body.getElementsByTagName('*') : [];
  for (let i = 0; i < all.length && out.length < max; i++) {
    const e = all[i];
    if (/^(script|style|noscript|meta|link|title|template|br|wbr|source|track|param|path|g|defs|use|stop|clippath|lineargradient|circle|rect|line|polyline|polygon|ellipse)$/i.test(e.tagName)) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.bottom <= 0 || r.right <= 0 || r.top >= vh || r.left >= vw) continue;
    const s = getComputedStyle(e);
    if (s.visibility === 'hidden' || s.display === 'none' || parseFloat(s.opacity) === 0 || s.pointerEvents === 'none') continue;
    const x = Math.max(0, r.left), y = Math.max(0, r.top), x2 = Math.min(vw, r.right), y2 = Math.min(vh, r.bottom);
    const role = roleOf(e);
    out.push({ selector: selector(e), short: short(e), tag: e.tagName.toLowerCase(), text: textOf(e), role: role, name: nameOf(e, role), x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10, w: Math.round((x2 - x) * 10) / 10, h: Math.round((y2 - y) * 10) / 10 });
  }
  return { url: location.href, title: document.title, width: vw, height: vh, elements: out };
})(__MAX__)"#;

/// A look at the page for pointing at an element: see [`PICK`].
pub fn pick(max: usize) -> String {
    format!("{} {}", marker("pick", &json!({"max": max})), PICK.replace("__PASSWORD__", IS_PASSWORD).replace("__WORDS__", WORDS).replace("__MAX__", &max.to_string()))
}

/// A click on the element named by `selector`, or by the `text` on it.
pub fn click(selector: Option<&str>, text: Option<&str>) -> String {
    let args = json!({"selector": selector, "text": text});
    format!(
        r#"{} (function(a) {{
  {WORDS}
  {FIND}
  const e = find(a);
  if (!e) return {{ ok: false, error: 'nothing on the page matches' }};
  e.scrollIntoView({{ block: 'center', inline: 'center' }});
  e.click();
  return {{ ok: true, tag: e.tagName.toLowerCase(), label: words(e).trim().replace(/\s+/g, ' ').slice(0, 80) }};
}})({args})"#,
        marker("click", &args)
    )
}

/// Focuses the field named by `selector`, or by its label `text`, unless it is a password field. Answers `password: true` for those.
pub fn focus_field(selector: Option<&str>, text: Option<&str>) -> String {
    let args = json!({"selector": selector, "text": text, "field": true});
    format!(
        r#"{} (function(a) {{
  {IS_PASSWORD}
  {WORDS}
  {FIND}
  const e = find(a);
  if (!e) return {{ ok: false, error: 'no field on the page matches' }};
  if (isPassword(e)) return {{ ok: false, password: true }};
  if (!/^(input|textarea|select)$/i.test(e.tagName) && !e.isContentEditable) return {{ ok: false, error: 'that is not a field' }};
  e.scrollIntoView({{ block: 'center', inline: 'center' }});
  e.focus();
  if (e.select) e.select();
  return {{ ok: true, tag: e.tagName.toLowerCase(), kind: (e.type || '').toLowerCase() }};
}})({args})"#,
        marker("focus", &args)
    )
}

/// The focused element, as far as the guard needs it: is it a password field now? Asked again just before text goes in.
pub fn focused_is_password() -> String {
    format!("{} (function() {{ {IS_PASSWORD} const e = document.activeElement; return {{ password: !!e && isPassword(e) }}; }})()", marker("focused", &json!({})))
}

/// The page's size in CSS pixels, for the screenshot.
pub fn size() -> String {
    format!("{} ({{ w: innerWidth, h: innerHeight }})", marker("size", &json!({})))
}

/// Where the page is now.
pub fn whereabouts() -> String {
    format!("{} ({{ url: location.href, title: document.title }})", marker("where", &json!({})))
}

/// Whether the page has finished loading.
pub fn ready_state() -> String {
    format!("{} document.readyState", marker("ready", &json!({})))
}

/// The marker's kind and arguments in an expression, for the fake server.
pub fn parse_marker(expression: &str) -> Option<(String, Value)> {
    let rest = expression.trim_start().strip_prefix("/*neko:")?;
    let body = rest.split("*/").next()?;
    let (kind, args) = body.split_once(' ').unwrap_or((body, "{}"));
    Some((kind.to_owned(), serde_json::from_str(&args.replace("*\\/", "*/")).unwrap_or(Value::Null)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_round_trips_even_with_a_comment_end_in_its_words() {
        let e = click(None, Some("a */ b"));
        let (kind, args) = parse_marker(&e).unwrap();
        assert_eq!(kind, "click");
        assert_eq!(args["text"], "a */ b");
        assert!(!e.split("*/").next().unwrap().contains("a */"), "the comment ends where the marker ends");
    }

    #[test]
    fn every_script_has_its_marker_and_a_password_guard_where_text_goes_in() {
        for (e, kind) in [(read(100), "read"), (size(), "size"), (whereabouts(), "where"), (ready_state(), "ready"), (focus_field(Some("#a"), None), "focus"), (focused_is_password(), "focused")] {
            assert_eq!(parse_marker(&e).unwrap().0, kind);
        }
        assert!(focus_field(None, Some("email")).contains("isPassword(e)"));
        assert!(read(10).contains("label: e.type === 'password' ? ''"), "a password field's label is not even read");
        // A typed value is never a label: only a button's own value says what it does (a real Chrome gave a field's value as its label).
        assert!(WORDS.contains("const button = /^(button|submit|reset)$/.test(t) ? e.value : ''"));
        for script in [read(10), click(Some("#a"), None), focus_field(Some("#a"), None)] {
            assert!(!script.contains("e.innerText || e.value"), "no script reads a field's value as words");
        }
    }
}
