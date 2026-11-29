//! The switch of a bundled plugin (docs/knowledge/browser.md): Rust that ships inside Neko and does nothing until the person turns
//! it on. Lane A's plugin host may fold this into its own records; until then this is the whole of "off by default".

use rusqlite::{OptionalExtension, params};

use crate::store::{Store, StoreError};

impl Store {
    /// Whether the bundled plugin `name` is on. Off when it never was turned on.
    pub fn bundled_on(&self, name: &str) -> Result<bool, StoreError> {
        Ok(self.conn.query_row("SELECT enabled FROM bundled_plugins WHERE name = ?1", [name], |r| r.get::<_, i64>(0)).optional()?.unwrap_or(0) != 0)
    }

    /// Turns the bundled plugin `name` on or off.
    pub fn set_bundled_on(&self, name: &str, on: bool, now_ms: i64) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO bundled_plugins (name, enabled, changed_ms) VALUES (?1, ?2, ?3) ON CONFLICT(name) DO UPDATE SET enabled = ?2, changed_ms = ?3",
            params![name, i64::from(on), now_ms],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::store::Store;

    #[test]
    fn a_bundled_plugin_is_off_until_turned_on() {
        let dir = std::env::temp_dir().join(format!("neko-bundled-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = Store::open(&dir.join("neko.sqlite3")).unwrap();
        assert!(!s.bundled_on("browser").unwrap());
        s.set_bundled_on("browser", true, 5).unwrap();
        assert!(s.bundled_on("browser").unwrap());
        s.set_bundled_on("browser", false, 6).unwrap();
        assert!(!s.bundled_on("browser").unwrap());
        assert!(!s.bundled_on("other").unwrap());
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
