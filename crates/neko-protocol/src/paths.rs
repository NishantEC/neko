//! A path as a person reads it. Inside a thread's folder it is relative ("test_calc.py"); under the person's home it is `~/…`;
//! anything else stays whole. On macOS `/tmp` and `/private/tmp` (also `/var`, `/etc`) are one folder, and the CLI names the second
//! while Neko may know the first, so both are read alike.

/// `/private/tmp/x` as `/tmp/x` (and `/var`, `/etc`), a trailing slash dropped.
fn norm(p: &str) -> &str {
    let p = p.trim_end_matches('/');
    if let Some(rest) = p.strip_prefix("/private") {
        for top in ["/tmp", "/var", "/etc"] {
            if rest == top || rest.strip_prefix(top).is_some_and(|r| r.starts_with('/')) {
                return rest;
            }
        }
    }
    p
}

fn below<'a>(path: &'a str, dir: &str) -> Option<&'a str> {
    let dir = norm(dir);
    if dir.is_empty() {
        return None;
    }
    norm(path).strip_prefix(dir).and_then(|r| r.strip_prefix('/')).filter(|r| !r.is_empty())
}

/// Relative to `workdir` when inside it, `~/…` when under `home`, else as given.
pub fn show(path: &str, workdir: &str, home: Option<&str>) -> String {
    if let Some(rest) = below(path, workdir) {
        return rest.to_owned();
    }
    if let Some(h) = home.map(norm).filter(|h| !h.is_empty()) {
        let n = norm(path);
        if n == h {
            return "~".to_owned();
        }
        if let Some(rest) = n.strip_prefix(h).and_then(|r| r.strip_prefix('/')) {
            return format!("~/{rest}");
        }
    }
    path.to_owned()
}

/// Whether two paths name one folder (a trailing slash, or `/private/tmp` against `/tmp`, does not make them two).
pub fn same(a: &str, b: &str) -> bool {
    !a.is_empty() && norm(a) == norm(b)
}

/// [`show`] with the home folder of this process.
pub fn show_here(path: &str, workdir: &str) -> String {
    let home = std::env::var("HOME").ok();
    show(path, workdir, home.as_deref())
}

#[cfg(test)]
mod tests {
    use super::show;

    #[test]
    fn inside_the_folder_a_path_is_relative_even_through_private() {
        assert_eq!(show("/private/tmp/work/copy/test_calc.py", "/tmp/work/copy", None), "test_calc.py");
        assert_eq!(show("/tmp/work/copy/src/a.rs", "/private/tmp/work/copy/", None), "src/a.rs");
        assert_eq!(show("/w/a", "/w", None), "a");
    }

    #[test]
    fn outside_it_a_path_under_home_reads_home_relative() {
        assert_eq!(show("/Users/example/notes/a.md", "/tmp/w", Some("/Users/example")), "~/notes/a.md");
        assert_eq!(show("/Users/example", "/tmp/w", Some("/Users/example/")), "~");
        assert_eq!(show("/Users/examplesmith/a", "/tmp/w", Some("/Users/example")), "/Users/examplesmith/a");
        assert_eq!(show("/etc/hosts", "/tmp/w", Some("/Users/example")), "/etc/hosts");
    }

    #[test]
    fn a_sibling_with_the_same_prefix_is_not_inside() {
        assert_eq!(show("/tmp/w-other/x", "/tmp/w", None), "/tmp/w-other/x");
        assert_eq!(show("src/a.rs", "/tmp/w", None), "src/a.rs");
    }
}
