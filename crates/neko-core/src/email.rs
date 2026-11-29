//! What the Email plugin keeps in the store (docs/knowledge/email.md): one row of settings. The app password is not here: it is in the
//! Keychain, under the plugin's own account, and only the daemon reads it. The switch is `bundled_plugins` (`bundled.rs`), as the
//! Browser's is: no row means off.

use neko_protocol::email::{EmailCheck, GMAIL_IMAP, GMAIL_SMTP};
use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

/// The settings row (Gmail's hosts and nothing else when it was never saved).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub address: String,
    pub imap_host: String,
    pub smtp_host: String,
    /// The cats that may use Email, by id.
    pub cats: Vec<String>,
    pub check: Option<EmailCheck>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { address: String::new(), imap_host: GMAIL_IMAP.to_owned(), smtp_host: GMAIL_SMTP.to_owned(), cats: Vec::new(), check: None }
    }
}

impl Settings {
    /// Whether the cat `cat` may use Email. A thread with no cat never may.
    pub fn allows(&self, cat: Option<&str>) -> bool {
        cat.is_some_and(|c| !c.is_empty() && self.cats.iter().any(|x| x == c))
    }
}

impl Store {
    pub fn email_settings(&self) -> Result<Settings, StoreError> {
        let row = self
            .conn
            .query_row("SELECT address, imap_host, smtp_host, cats, check_ok, check_words, check_ms FROM email_settings WHERE id = 1", [], |r| {
                let ok: Option<i64> = r.get(4)?;
                let cats: String = r.get(3)?;
                Ok(Settings {
                    address: r.get(0)?,
                    imap_host: r.get(1)?,
                    smtp_host: r.get(2)?,
                    cats: serde_json::from_str(&cats).unwrap_or_default(),
                    check: ok.map(|ok| EmailCheck { ok: ok != 0, words: r.get(5).unwrap_or_default(), at_ms: r.get(6).unwrap_or(0) }),
                })
            })
            .optional()?;
        Ok(row.unwrap_or_default())
    }

    fn email_touch(&self) -> Result<(), StoreError> {
        self.conn.execute("INSERT OR IGNORE INTO email_settings (id) VALUES (1)", [])?;
        Ok(())
    }

    /// Keeps the address and the hosts. What was checked before no longer counts for them, so the last check is forgotten when any changed.
    pub fn save_email(&self, address: &str, imap_host: &str, smtp_host: &str) -> Result<(), StoreError> {
        self.email_touch()?;
        let was = self.email_settings()?;
        let same = (was.address.as_str(), was.imap_host.as_str(), was.smtp_host.as_str()) == (address, imap_host, smtp_host);
        self.conn.execute("UPDATE email_settings SET address = ?1, imap_host = ?2, smtp_host = ?3 WHERE id = 1", params![address, imap_host, smtp_host])?;
        if !same {
            self.conn.execute("UPDATE email_settings SET check_ok = NULL, check_words = '', check_ms = 0 WHERE id = 1", [])?;
        }
        Ok(())
    }

    /// Exactly these cats may use Email.
    pub fn set_email_cats(&self, cats: &[String]) -> Result<(), StoreError> {
        self.email_touch()?;
        self.conn.execute("UPDATE email_settings SET cats = ?1 WHERE id = 1", [serde_json::to_string(cats).unwrap_or_else(|_| "[]".into())])?;
        Ok(())
    }

    pub fn set_email_check(&self, ok: bool, words: &str, now_ms: i64) -> Result<(), StoreError> {
        self.email_touch()?;
        self.conn.execute("UPDATE email_settings SET check_ok = ?1, check_words = ?2, check_ms = ?3 WHERE id = 1", params![i64::from(ok), words, now_ms])?;
        Ok(())
    }

    /// Forgets every setting (Remove).
    pub fn forget_email(&self) -> Result<(), StoreError> {
        self.conn.execute("DELETE FROM email_settings", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (Store, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("neko-email-core-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (Store::open(&dir.join("neko.sqlite3")).unwrap(), dir)
    }

    #[test]
    fn nothing_is_set_at_first_and_gmail_is_filled_in() {
        let (s, dir) = store("first");
        let e = s.email_settings().unwrap();
        assert_eq!((e.address.as_str(), e.imap_host.as_str(), e.smtp_host.as_str(), e.cats.len(), e.check.clone()), ("", GMAIL_IMAP, GMAIL_SMTP, 0, None));
        assert!(!e.allows(Some("cat_mochi")) && !e.allows(None), "no cat may use it until the person says which");
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn settings_cats_and_the_check_are_kept_and_a_change_forgets_the_check() {
        let (s, dir) = store("kept");
        s.save_email("asha@example.com", "imap.example.com", "smtp.example.com").unwrap();
        s.set_email_cats(&["cat_mochi".to_owned()]).unwrap();
        s.set_email_check(true, "Both logins work.", 77).unwrap();
        let e = s.email_settings().unwrap();
        assert_eq!((e.address.as_str(), e.cats.clone(), e.check.clone()), ("asha@example.com", vec!["cat_mochi".to_owned()], Some(EmailCheck { ok: true, words: "Both logins work.".into(), at_ms: 77 })));
        assert!(e.allows(Some("cat_mochi")) && !e.allows(Some("cat_miso")));
        s.save_email("asha@example.com", "imap.example.com", "smtp.example.com").unwrap();
        assert!(s.email_settings().unwrap().check.is_some(), "saving the same thing keeps the check");
        s.save_email("asha@example.com", "imap.example.com", "smtp2.example.com").unwrap();
        assert!(s.email_settings().unwrap().check.is_none(), "another host: the check no longer counts");
        s.forget_email().unwrap();
        assert_eq!(s.email_settings().unwrap(), Settings::default());
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
