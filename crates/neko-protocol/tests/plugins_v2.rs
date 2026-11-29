//! Manifest format 2 (docs/knowledge/plugins.md, ADR 0003): reading it, what it must agree with, the digest over its files, the lines
//! for a change, the card in plain words (golden text for three manifests) and the pinned digests of format 1.

use neko_protocol::plugins::{Effects, FORMAT_2, Manifest, Mode, SendMode, Tier, sha256_hex};

const MAIL: &str = include_str!("fixtures/plugins/acme-mail.json");
const POSTER: &str = include_str!("fixtures/plugins/acme-poster.json");
const DOCS_V1: &str = include_str!("fixtures/plugins/acme-docs-v1.json");

/// The files a fixture folder would hold, by path.
fn folder(path: &str) -> Result<Vec<u8>, String> {
    match path {
        "server.js" => Ok(b"console.log('miso');\n".to_vec()),
        "views/drafts.json" => Ok(b"{\"cards\": []}\n".to_vec()),
        _ => Err("it is not in the folder.".into()),
    }
}

fn hashed(text: &str) -> Manifest {
    let mut m = Manifest::parse_file(text).unwrap();
    m.hash_files(&folder).unwrap();
    m
}

fn bad(from: &str, to: &str) -> String {
    Manifest::parse_file(&MAIL.replacen(from, to, 1)).unwrap_err()
}

#[test]
fn format_1_digests_do_not_change() {
    let m = Manifest::parse_file(DOCS_V1).unwrap();
    assert!(!m.is_v2() && m.grants.is_none() && m.files.is_empty());
    // Computed outside Rust (python's hashlib over the canonical JSON as format 1 always wrote it).
    assert_eq!(m.digest(None), "sha256:f6758568cef5b1a89cbc470d64a7fedb0e94a88001e427629b5bcd9ed7834afb");
    assert_eq!(m.digest(Some("/Users/example/plugins/acme-docs")), "sha256:b33d86e00ae6bd321446912bfee1d11cbc323a9e68cdab0d0fa8ed5fa13f9316");
    // Nothing of format 2 leaks into its canonical form.
    let json = serde_json::to_string(&m).unwrap();
    for k in ["tier", "grants", "budget", "files", "limitations", "api", "tests"] {
        assert!(!json.contains(&format!("\"{k}\"")), "{k} in {json}");
    }
    // The derived grants are the most it could mean, and never a different digest.
    let g = m.grants();
    assert_eq!((g.net.as_slice(), g.fs.as_slice(), g.exec.as_slice(), g.secrets.as_slice()), (&["*".to_owned()][..], &["*".to_owned()][..], &["node".to_owned()][..], &["token".to_owned()][..]));
    assert_eq!(g.effects, Effects { read: Mode::Ask, write: Mode::Ask, draft: Mode::Ask, send: SendMode::Outbox, spend: Mode::Ask, delete: Mode::Ask });
}

#[test]
fn format_2_reads_into_the_one_shape() {
    let m = hashed(MAIL);
    assert!(m.is_v2() && m.neko_plugin == FORMAT_2 && m.tier == Some(Tier::Mcp));
    assert_eq!(m.mcp.command.as_deref(), Some("node"));
    assert_eq!(m.settings.len(), 1);
    let g = m.grants();
    assert_eq!(g.net, vec!["imap.example.com"]);
    assert!(g.needs_you && !g.notify);
    assert_eq!(g.effects.send, SendMode::Outbox);
    assert_eq!(g.effects.write, Mode::Off, "what is not said is not granted");
    assert_eq!(m.budget().calls_per_day, Some(500));
    // The files are sorted whatever order they were listed in, and hashed.
    let paths: Vec<_> = m.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["server.js", "views/drafts.json"]);
    assert_eq!(m.files[0].sha256, sha256_hex(b"console.log('miso');\n"));
    // What the host stores and sends reads back as the same manifest.
    let back: Manifest = serde_json::from_str(&serde_json::to_string(&m).unwrap()).unwrap();
    assert_eq!(back, m);
    assert!(back.validate().is_ok());
}

#[test]
fn the_digest_covers_the_files() {
    let a = hashed(MAIL);
    assert!(a.digest(None).starts_with("sha256:"));
    assert_eq!(a.digest(None), hashed(MAIL).digest(None));
    // Listing the same files in another order is the same plugin.
    let reordered = MAIL.replace("[\"views/drafts.json\", \"server.js\"]", "[\"server.js\", \"views/drafts.json\"]");
    assert_ne!(reordered, MAIL);
    assert_eq!(hashed(&reordered).digest(None), a.digest(None));
    // A changed file is a different digest, though the manifest is word for word the same.
    let mut b = Manifest::parse_file(MAIL).unwrap();
    b.hash_files(&|p| if p == "server.js" { Ok(b"console.log('mochi');\n".to_vec()) } else { folder(p) }).unwrap();
    assert_ne!(a.digest(None), b.digest(None));
    assert_eq!(a.changes_from(&hashed(MAIL), None), vec!["Something else in the manifest changed."]);
    assert_eq!(b.changes_from(&a, None), vec!["File changed: server.js"]);
    // The label of format 2 is its own, so a v1 and a v2 manifest can never share a digest.
    assert_ne!(a.digest(None), Manifest::parse_file(DOCS_V1).unwrap().digest(None));
    // A listed file that is not there is refused by name rather than approved without it.
    let mut c = Manifest::parse_file(MAIL).unwrap();
    let e = c.hash_files(&|p| if p == "server.js" { Err("it is not in the folder.".into()) } else { folder(p) }).unwrap_err();
    assert_eq!(e, "server.js is listed in neko-plugin.json, but it is not in the folder.");
}

#[test]
fn a_changed_manifest_says_what_differs_in_words() {
    let old = hashed(MAIL);
    let new = hashed(&MAIL.replace("\"net\": [\"imap.example.com\"]", "\"net\": [\"imap.example.com\", \"smtp.example.com\"]").replace("\"read\": \"on\"", "\"read\": \"ask\"").replace("\"needs_you\": true,", "\"notify\": true,"));
    let lines = new.changes_from(&old, None);
    assert!(lines.contains(&"Internet: imap.example.com to imap.example.com, smtp.example.com".to_owned()), "{lines:?}");
    assert!(lines.contains(&"Reading: allowed to asks you each time".to_owned()), "{lines:?}");
    assert!(lines.contains(&"Now also: Mac notifications: may show them".to_owned()), "{lines:?}");
    assert!(lines.contains(&"No longer: Needs you: may add items".to_owned()), "{lines:?}");
    // The budget is a line too.
    let dearer = hashed(&MAIL.replace("\"calls_per_day\": 500", "\"calls_per_day\": 5000"));
    assert!(dearer.changes_from(&old, None).iter().any(|l| l.starts_with("Asks for: ")));
    // A file added and one removed.
    let mut fewer = old.clone();
    fewer.files.pop();
    assert!(fewer.changes_from(&old, None).contains(&"File removed: views/drafts.json".to_owned()));
    assert!(old.changes_from(&fewer, None).contains(&"New file: views/drafts.json".to_owned()));
}

#[test]
fn unknown_keys_are_refused_and_so_are_things_not_built_yet() {
    assert!(bad("\"api\": \"^1\"", "\"api\": \"^1\", \"colour\": \"blue\"").contains("unknown field"));
    assert!(bad("\"net\"", "\"nett\"").contains("unknown field"), "a misspelt grant is not ignored");
    assert!(bad("\"read\": \"on\"", "\"reed\": \"on\"").contains("unknown field"));
    assert!(bad("\"usd_per_month\"", "\"usd\"").contains("unknown field"));
    assert!(bad("\"settings\":", "\"setting\":").contains("unknown field"));
    assert!(bad("\"send\": \"outbox\"", "\"send\": \"on\"").contains("cannot be read"), "send has no `on`");
    assert!(bad("\"send\": \"outbox\"", "\"send\": \"ask\"").contains("cannot be read"));
    assert!(bad("\"tier\": \"mcp\"", "\"tier\": \"script\"").contains("not available in this Neko yet"));
    assert!(bad("\"tier\": \"mcp\"", "\"tier\": \"bundled\"").contains("not available in this Neko yet"));
    assert!(bad("\"settings\":", "\"views\": [{\"id\": \"a\"}], \"settings\":").contains("“views” in contributes is not available"));
    assert!(bad("\"mcp\": {", "\"channels\": [{}], \"mcp\": {").contains("“channels” in contributes"));
    assert!(bad("\"tier\": \"mcp\",", "").contains("cannot be read"), "the tier is required");
    // Format 1 does not take format 2's keys.
    let v1_with_grants = DOCS_V1.replace("\"kind\": \"mcp\",", "\"kind\": \"mcp\", \"grants\": {},");
    assert!(Manifest::parse_file(&v1_with_grants).unwrap_err().contains("belong to format 2"));
    // And a v2 file in v1's layout is not read as one.
    assert!(Manifest::parse_file(&DOCS_V1.replace("\"neko_plugin\": 1", "\"neko_plugin\": 2")).unwrap_err().contains("unknown field"));
}

#[test]
fn the_grants_have_to_agree_with_what_the_plugin_runs_and_declares() {
    assert!(bad("\"exec\": [\"node\"],", "").contains("runs node but grants.exec does not list it"));
    assert!(bad("\"exec\": [\"node\"]", "\"exec\": [\"python3\"]").contains("runs node"));
    assert!(bad("\"secrets\": [\"pass\"],", "").contains("secret, but grants.secrets does not list it"));
    assert!(bad("\"secrets\": [\"pass\"]", "\"secrets\": [\"pass\", \"other\"]").contains("not a secret setting"));
    assert!(bad("\"files\": [\"views/drafts.json\", \"server.js\"]", "\"files\": [\"views/drafts.json\"]").contains("does not list server.js"));
    assert!(bad("\"calls_per_day\": 500", "\"calls_per_day\": 0").contains("calls_per_day"));
    assert!(bad("\"usd_per_month\": 0", "\"usd_per_month\": 5").contains("effects.spend is off"));
    assert!(bad("\"send\": \"outbox\"", "\"send\": \"outbox\", \"spend\": \"ask\"").contains("asks for $0"));
    assert!(bad("\"imap.example.com\"", "\"imap.example.com\", \"*\"").contains("already means any address"));
    assert!(bad("\"imap.example.com\"", "\"imap example\"").contains("not a host name"));
    assert!(bad("\"api\": \"^1\"", "\"api\": \"^2\"").contains("plugin API"));
    assert!(bad("\"views/drafts.json\"", "\"../views/drafts.json\"").contains("not a file path"));
    assert!(bad("\"views/drafts.json\"", "\"/etc/hosts\"").contains("not a file path"));
    assert!(bad("\"views/drafts.json\"", "\"server.js\"").contains("listed twice"));
    assert!(bad("\"views/drafts.json\"", "\"neko-plugin.json\"").contains("covered already"));
    assert!(bad("\"tests/\"", "\"../tests\"").contains("not a folder inside"));
    assert!(bad("\"limitations\": \"Cannot send. Drafts only. Reads the folders you choose.\",", "\"limitations\": \"a\\nb\",").contains("one line"));
    // A web plugin names its host.
    assert!(Manifest::parse_file(&POSTER.replace("\"api.example.com\"]", "\"other.example.com\"]")).unwrap_err().contains("connects to api.example.com"));
}

#[test]
fn the_card_says_it_in_plain_words_mail() {
    check_golden("acme-mail", &hashed(MAIL).card_text(Some("/Users/example/plugins/acme-mail")));
}

#[test]
fn the_card_says_it_in_plain_words_poster() {
    check_golden("acme-poster", &hashed(POSTER).card_text(None));
}

#[test]
fn the_card_says_it_in_plain_words_for_a_format_1_plugin() {
    check_golden("acme-docs-v1", &Manifest::parse_file(DOCS_V1).unwrap().card_text(Some("/Users/example/plugins/acme-docs")));
}

/// Compares `text` with `tests/golden/<name>.txt`; `NEKO_BLESS=1` rewrites the file (read the diff before committing it).
fn check_golden(name: &str, text: &str) {
    let path = format!("{}/tests/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("NEKO_BLESS").is_some() {
        std::fs::write(&path, text).unwrap();
    }
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(text, want, "the card for {name} changed; if that is meant, run with NEKO_BLESS=1 and read the diff");
}

#[test]
fn the_ask_carries_the_card_and_is_still_read_without_one() {
    let m = hashed(MAIL);
    let sections = m.card();
    let titles: Vec<_> = sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["What it can touch", "What it can do", "What it can spend", "What it can send", "Its files", "In its own words", "What Neko cannot promise yet"]);
}
