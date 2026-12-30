//! Runs the `forscore` program against small invented libraries.
//!
//! Each test gets its own HOME in the temp folder, so no test can reach a real library.

use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use plist::{Dictionary, Value as Plist};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;

const FINGERPRINT: &str = include_str!("fingerprints/forscore-15.0.7.fingerprint");
const PREFERENCES: &str = "Library/Containers/com.mgsdevelopment.forscore/Data/Library/Preferences";

const SCORE: i64 = 1;
const BARE_SCORE: i64 = 2;
const BOOKMARK: i64 = 3;

/// First ZMETA row for ratings and for difficulties. The rows for rating 5 and difficulty 3
/// are missing on purpose.
const RATING_ROWS: i64 = 30;
const DIFFICULTY_ROWS: i64 = 40;

struct Output {
    ok: bool,
    stdout: String,
    stderr: String,
}

impl Output {
    fn json(&self) -> Value {
        assert!(self.ok, "{}", self.stderr);
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.stdout))
    }
}

struct Library {
    home: PathBuf,
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}

impl Library {
    fn new() -> Self {
        let home = std::env::temp_dir().join(format!("forscore-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(home.join(PREFERENCES).join("Sync")).unwrap();
        let library = Library { home };

        let db = Connection::open(library.db_path()).unwrap();
        for line in FINGERPRINT.lines() {
            if line.starts_with("CREATE TABLE") {
                db.execute_batch(line).unwrap();
            }
        }
        // The counter is higher than the highest key in use, as after a deletion in forScore
        db.execute_batch(
            "INSERT INTO Z_PRIMARYKEY VALUES (9, 'Meta', 0, 90);
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE) VALUES
               (10, 10, 1, 'Used Composer'), (11, 10, 1, 'Unused Composer');
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE2) VALUES (12, 12, 1, 'Test Genre');
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE3) VALUES
               (13, 13, 1, 'zz-tag'), (14, 13, 1, 'aa-tag');
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE4) VALUES (15, 14, 1, 'Test Label');
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE5) VALUES
               (31, 15, 1, 1), (32, 15, 1, 2), (33, 15, 1, 3), (34, 15, 1, 4);
             INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE1) VALUES (41, 11, 1, 1), (42, 11, 1, 2);
             INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZSORTTITLE, ZUUID, ZKEY,
                                ZRATING, ZDIFFICULTY, ZBPM) VALUES
               (1, 6, 1, 'full.pdf', 'Full', 'full', 'U1', 110, 33, 42, 90),
               (2, 6, 1, 'bare.pdf', 'Bare', 'bare', NULL, NULL, NULL, NULL, NULL);
             INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZUUID, ZSCORE, ZSTARTPAGE,
                                ZENDPAGE) VALUES (3, 5, 1, 'full.pdf', 'Mark', 'U3', 1, 2, 3);
             INSERT INTO Z_4COMPOSERS (Z_4ITEMS1, Z_10COMPOSERS) VALUES (1, 10);
             INSERT INTO Z_4GENRES (Z_4ITEMS4, Z_12GENRES) VALUES (1, 12);
             INSERT INTO Z_4KEYWORDS (Z_4ITEMS5, Z_13KEYWORDS) VALUES (1, 13);
             INSERT INTO Z_4LABELS (Z_4ITEMS2, Z_14LABELS) VALUES (1, 15);
             INSERT INTO ZLIBRARY (Z_PK, Z_ENT, Z_OPT, ZTITLE) VALUES (1, 7, 1, 'Lib');
             INSERT INTO Z_4LIBRARIES (Z_4ITEMS3, Z_7LIBRARIES) VALUES (2, 1);
             INSERT INTO ZSETLIST (Z_PK, Z_ENT, Z_OPT, ZTITLE) VALUES (1, 19, 1, 'Set');
             INSERT INTO ZCYLON (Z_PK, Z_ENT, Z_OPT, ZITEM, Z4_ITEM, ZSETLIST, ZUUID)
               VALUES (1, 2, 1, 2, 6, 1, 'C1');",
        )
        .unwrap();

        let mut bookmark = Dictionary::new();
        bookmark.insert("Identifier".into(), "U3".into());
        let mut itm = Dictionary::new();
        itm.insert("title".into(), "Full".into());
        itm.insert("keywords".into(), "zz-tag".into());
        itm.insert("bookmarks".into(), Plist::Array(vec![bookmark.into()]));
        let mut plist = Vec::new();
        plist::to_writer_binary(&mut plist, &Plist::Dictionary(itm)).unwrap();
        let file = fs::File::create(library.itm_path()).unwrap();
        let mut gzip = GzEncoder::new(file, Compression::default());
        gzip.write_all(&plist).unwrap();
        gzip.finish().unwrap();

        library
    }

    fn db_path(&self) -> PathBuf {
        self.home.join(PREFERENCES).join("library.4sl")
    }

    fn itm_path(&self) -> PathBuf {
        self.home.join(PREFERENCES).join("Sync/full.pdf.itm")
    }

    fn run(&self, args: &[&str]) -> Output {
        let output = Command::new(env!("CARGO_BIN_EXE_forscore"))
            .args(args)
            .env("HOME", &self.home)
            .current_dir(&self.home)
            .output()
            .unwrap();
        Output {
            ok: output.status.success(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }

    fn execute(&self, sql: &str) {
        let db = Connection::open(self.db_path()).unwrap();
        db.execute_batch(sql).unwrap();
    }

    /// A number from one column of one item
    fn item(&self, id: i64, column: &str) -> Option<i64> {
        let db = Connection::open(self.db_path()).unwrap();
        db.query_row(
            &format!("SELECT {column} FROM ZITEM WHERE Z_PK = ?"),
            [id],
            |row| row.get(0),
        )
        .unwrap()
    }

    fn itm(&self) -> Dictionary {
        let mut plist = Vec::new();
        GzDecoder::new(fs::File::open(self.itm_path()).unwrap())
            .read_to_end(&mut plist)
            .unwrap();
        plist::from_bytes::<Plist>(&plist)
            .unwrap()
            .into_dictionary()
            .unwrap()
    }

    fn itm_bookmark(&self) -> Dictionary {
        self.itm()["bookmarks"].as_array().unwrap()[0]
            .as_dictionary()
            .unwrap()
            .clone()
    }

    /// The bytes of the database and of the sync file
    fn bytes(&self) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(self.db_path()).unwrap(),
            fs::read(self.itm_path()).unwrap(),
        )
    }

    fn import(&self, csv: &str, extra: &[&str]) -> Output {
        fs::write(self.home.join("in.csv"), csv).unwrap();
        let mut args = vec!["import", "csv", "in.csv"];
        args.extend(extra);
        self.run(&args)
    }
}

fn integer(dict: &Dictionary, key: &str) -> i64 {
    dict[key].as_signed_integer().unwrap()
}

// Tags and labels

#[test]
fn tags_and_labels_in_show_json_and_csv() {
    let library = Library::new();

    let text = library.run(&["scores", "show", "1"]).stdout;
    assert!(text.contains("Keywords:   zz-tag"), "{text}");
    assert!(text.contains("Labels:     Test Label"), "{text}");

    let score = library.run(&["scores", "show", "1", "--json"]).json();
    assert_eq!(score["keywords"], serde_json::json!(["zz-tag"]));
    assert_eq!(score["labels"], serde_json::json!(["Test Label"]));

    assert!(library.run(&["export", "csv", "-o", "out.csv"]).ok);
    let mut csv = csv::Reader::from_path(library.home.join("out.csv")).unwrap();
    let headers = csv.headers().unwrap().clone();
    let column = |name| headers.iter().position(|h| h == name).unwrap();
    let full = csv
        .records()
        .map(|r| r.unwrap())
        .find(|r| &r[column("id")] == "1")
        .unwrap();
    assert_eq!(&full[column("keywords")], "zz-tag");
    assert_eq!(&full[column("labels")], "Test Label");
}

#[test]
fn tags_ls() {
    let library = Library::new();
    let tags = library.run(&["tags", "ls", "--json"]).json();
    assert_eq!(tags[0]["name"], "aa-tag");
    assert_eq!(tags[1]["name"], "zz-tag");
}

#[test]
fn edit_tags_replaces_creates_and_removes() {
    let library = Library::new();
    let tags = |library: &Library| {
        library.run(&["scores", "show", "1", "--json"]).json()["keywords"].clone()
    };

    let output = library.run(&["scores", "edit", "1", "--tags", "aa-tag, new tag,,new tag"]);
    assert!(output.ok, "{}", output.stderr);
    assert_eq!(tags(&library), serde_json::json!(["aa-tag", "new tag"]));
    assert_eq!(
        library.itm()["keywords"].as_string(),
        Some("aa-tag, new tag")
    );

    // The new row takes the next key from the counter, not from the highest row
    let db = Connection::open(library.db_path()).unwrap();
    let new_row: (i64, i64, i64) = db
        .query_row(
            "SELECT Z_PK, Z_ENT, (SELECT Z_MAX FROM Z_PRIMARYKEY WHERE Z_ENT = 9)
             FROM ZMETA WHERE ZVALUE3 = 'new tag'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(new_row, (91, 13, 91));

    assert!(library.run(&["scores", "edit", "1", "--tags", ""]).ok);
    assert_eq!(tags(&library), serde_json::json!([]));
    assert!(!library.itm().contains_key("keywords"));
}

#[test]
fn new_genre_moves_the_key_counter() {
    let library = Library::new();
    assert!(library.run(&["scores", "edit", "1", "--genre", "New"]).ok);
    let db = Connection::open(library.db_path()).unwrap();
    let keys: (i64, i64) = db
        .query_row(
            "SELECT Z_PK, (SELECT Z_MAX FROM Z_PRIMARYKEY WHERE Z_ENT = 9)
             FROM ZMETA WHERE ZVALUE2 = 'New'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(keys, (91, 91));
}

// Rating and difficulty

#[test]
fn edit_score_links_rating_and_difficulty() {
    let library = Library::new();
    let output = library.run(&["scores", "edit", "1", "--rating", "4", "--difficulty", "1"]);
    assert!(output.ok, "{}", output.stderr);

    assert_eq!(library.item(SCORE, "ZRATING"), Some(RATING_ROWS + 4));
    assert_eq!(
        library.item(SCORE, "ZDIFFICULTY"),
        Some(DIFFICULTY_ROWS + 1)
    );
    let score = library.run(&["scores", "show", "1", "--json"]).json();
    assert_eq!(score["rating"], 4);
    assert_eq!(score["difficulty"], 1);
    // The sync file holds the number, not the link
    assert_eq!(integer(&library.itm(), "rating"), 4);
    assert_eq!(integer(&library.itm(), "difficulty"), 1);
}

#[test]
fn edit_bookmark_links_rating_and_difficulty() {
    let library = Library::new();
    let output = library.run(&[
        "bookmarks",
        "edit",
        "3",
        "--rating",
        "2",
        "--difficulty",
        "2",
        "--key",
        "Cb Major",
    ]);
    assert!(output.ok, "{}", output.stderr);

    assert_eq!(library.item(BOOKMARK, "ZRATING"), Some(RATING_ROWS + 2));
    assert_eq!(
        library.item(BOOKMARK, "ZDIFFICULTY"),
        Some(DIFFICULTY_ROWS + 2)
    );
    assert_eq!(library.item(BOOKMARK, "ZKEY"), Some(100));
    let bookmark = library.itm_bookmark();
    assert_eq!(integer(&bookmark, "Rating"), 2);
    assert_eq!(integer(&bookmark, "Difficulty"), 2);
    assert_eq!(integer(&bookmark, "Key"), 100);
}

#[test]
fn damaged_ratings_can_be_shown() {
    let library = Library::new();
    for (value, line) in [
        (-2, "Rating:      (-2)"),
        (i32::MAX, "Rating:     ★★★★★ (2147483647)"),
    ] {
        library.execute(&format!(
            "UPDATE ZMETA SET ZVALUE5 = {value} WHERE Z_PK = 33;
             UPDATE ZITEM SET ZRATING = 33 WHERE Z_PK = 3;"
        ));
        for command in [["scores", "show", "1"], ["bookmarks", "show", "3"]] {
            let output = library.run(&command);
            assert!(
                output.stdout.contains(line),
                "{}{}",
                output.stdout,
                output.stderr
            );
        }
        assert!(library.run(&["scores", "ls"]).ok);
    }
}

#[test]
fn refused_edit_changes_nothing() {
    let library = Library::new();
    let before = library.bytes();

    for (args, message) in [
        (["--rating", "6"], "Must be 1-5"),
        (["--rating", "0"], "Must be 1-5"),
        (["--difficulty", "4"], "Must be 1-3"),
        (["--rating", "5"], "no entry for rating 5"),
        (["--difficulty", "3"], "no entry for difficulty 3"),
        (["--key", "H Major"], "Invalid key format"),
    ] {
        for target in [["scores", "edit", "1"], ["bookmarks", "edit", "3"]] {
            for dry_run in [&["--dry-run"][..], &[]] {
                // The title is valid, but it must not be written either
                let args = [&target[..], &["--title", "New"], &args[..], dry_run].concat();
                let output = library.run(&args);
                assert!(!output.ok, "{args:?}");
                assert!(output.stderr.contains(message), "{}", output.stderr);
                assert!(library.bytes() == before, "{args:?} changed the library");
            }
        }
    }
}

#[test]
fn dry_run_changes_nothing() {
    let library = Library::new();
    let before = library.bytes();
    let output = library.run(&[
        "scores",
        "edit",
        "1",
        "--key",
        "Bb Major",
        "--rating",
        "4",
        "--difficulty",
        "1",
        "--tags",
        "new",
        "--dry-run",
    ]);
    assert!(output.ok, "{}", output.stderr);
    for line in [
        "Key: C Major -> Bb Major",
        "Rating: 3 -> 4",
        "Difficulty: 2 -> 1",
        "Tags: zz-tag -> new",
    ] {
        assert!(output.stdout.contains(line), "{}", output.stdout);
    }
    assert!(library.bytes() == before);
}

// Import

#[test]
fn import_links_values_and_names_refused_ones() {
    let library = Library::new();
    let csv = "id,title,key,rating,difficulty\n\
               1,Full,H Major,4,1\n\
               2,Bare,Fb Minor,5,9\n\
               99,Missing,C Major,1,1\n";

    let before = library.bytes();
    let dry = library.import(csv, &["--dry-run"]);
    assert!(dry.ok, "{}", dry.stderr);
    assert!(library.bytes() == before);

    let output = library.import(csv, &[]);
    assert!(output.ok, "{}", output.stderr);
    assert_eq!(library.item(SCORE, "ZKEY"), Some(110));
    assert_eq!(library.item(SCORE, "ZRATING"), Some(RATING_ROWS + 4));
    assert_eq!(
        library.item(SCORE, "ZDIFFICULTY"),
        Some(DIFFICULTY_ROWS + 1)
    );
    assert_eq!(library.item(BARE_SCORE, "ZKEY"), Some(401));
    assert_eq!(library.item(BARE_SCORE, "ZRATING"), None);
    assert_eq!(library.item(BARE_SCORE, "ZDIFFICULTY"), None);

    for output in [&dry, &output] {
        for message in [
            "Score ID 1: key refused. Invalid key format: H Major",
            "Score ID 2: rating refused. This library has no entry for rating 5",
            "Score ID 2: difficulty refused. Invalid difficulty: 9",
            "Score ID 99 not found",
        ] {
            assert!(output.stderr.contains(message), "{}", output.stderr);
        }
        assert!(
            output
                .stdout
                .contains("1 key(s), 1 rating(s), 1 difficulty value(s)"),
            "{}",
            output.stdout
        );
    }
}

#[test]
fn import_ignores_rows_that_change_nothing() {
    let library = Library::new();
    library.execute("INSERT INTO Z_4COMPOSERS (Z_4ITEMS1, Z_10COMPOSERS) VALUES (1, 11)");
    let before = library.bytes();

    // Row 1 has the values of the library. Row 2 has empty cells and a refused rating.
    let csv = "id,title,composer,genre,key,rating,difficulty\n\
               1,Full,Used Composer; Unused Composer,Test Genre, C Major ,3,2\n\
               2,,,,   ,9,\n";
    let dry = library.import(csv, &["--dry-run"]);
    assert!(
        dry.stdout.contains("Would update 0 scores"),
        "{}",
        dry.stdout
    );
    let output = library.import(csv, &[]);
    assert!(
        output.stdout.contains("Updated 0 scores"),
        "{}",
        output.stdout
    );
    assert!(!output.stderr.contains("key refused"), "{}", output.stderr);
    assert!(library.bytes() == before);

    let output = library.import("id,key,rating\n1, C Major ,3\n2, Bb Major ,\n", &[]);
    assert!(
        output.stdout.contains("Updated 1 scores"),
        "{}",
        output.stdout
    );
    assert_eq!(library.item(BARE_SCORE, "ZKEY"), Some(700));
    assert_eq!(library.item(BARE_SCORE, "Z_OPT"), Some(2));
    assert_eq!(library.item(SCORE, "Z_OPT"), Some(1));
    assert_eq!(library.item(SCORE, "ZMODIFIED"), None);
}

#[test]
fn import_with_a_broken_line_changes_nothing() {
    let library = Library::new();
    let output = library.import("id,title\n1,Changed\n2,Too,many,cells\n", &[]);
    assert!(!output.ok);
    let score = library.run(&["scores", "show", "1", "--json"]).json();
    assert_eq!(score["title"], "Full");
}

#[test]
fn export_and_import_keep_all_42_keys() {
    let library = Library::new();
    let codes: Vec<i64> = (1..=7)
        .flat_map(|note| (0..=2).flat_map(move |acc| (0..=1).map(move |m| (note, acc, m))))
        .map(|(note, accidental, mode)| note * 100 + accidental * 10 + mode)
        .collect();
    assert_eq!(codes.len(), 42);

    let db = Connection::open(library.db_path()).unwrap();
    for code in &codes {
        db.execute(
            "INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZKEY)
             VALUES (?1 + 1000, 6, 1, ?1 || '.pdf', 'Key ' || ?1, ?1)",
            params![code],
        )
        .unwrap();
    }

    assert!(library.run(&["export", "csv", "-o", "in.csv"]).ok);
    db.execute("UPDATE ZITEM SET ZKEY = NULL", []).unwrap();
    let output = library.run(&["import", "csv", "in.csv"]);
    assert!(output.ok && !output.stdout.contains("Refused"));
    for code in codes {
        assert_eq!(library.item(code + 1000, "ZKEY"), Some(code));
    }
}

// JSON

#[test]
fn json_has_all_fields_and_no_title_line() {
    let library = Library::new();
    let fields = [
        "id",
        "path",
        "title",
        "sort_title",
        "uuid",
        "rating",
        "difficulty",
        "key",
        "bpm",
        "start_page",
        "end_page",
        "composers",
        "genres",
        "keywords",
        "labels",
    ];

    let bare = library.run(&["scores", "show", "2", "--json"]).json();
    let from_setlist = library.run(&["setlists", "show", "Set", "--json"]).json();
    let from_library = library.run(&["libraries", "show", "Lib", "--json"]).json();
    let from_search = library.run(&["scores", "search", "Bare", "--json"]).json();
    for score in [&bare, &from_setlist[0], &from_library[0], &from_search[0]] {
        let object = score.as_object().unwrap();
        assert_eq!(object.len(), fields.len());
        for field in fields {
            assert!(object.contains_key(field), "{field} is missing");
        }
        assert!(object["key"].is_null());
        assert_eq!(object["composers"], serde_json::json!([]));
    }

    let setlists = library.run(&["setlists", "ls", "--json"]).json();
    assert!(setlists[0].as_object().unwrap().contains_key("uuid"));
    let none = library.run(&["bookmarks", "ls", "2", "--json"]).json();
    assert_eq!(none, serde_json::json!([]));

    let text = library.run(&["setlists", "show", "Set"]).stdout;
    assert!(text.starts_with("Setlist: Set (1 scores)"), "{text}");
}

#[test]
fn composers_ls_unused() {
    let library = Library::new();
    let composers = library
        .run(&["composers", "ls", "--unused", "--json"])
        .json();
    assert_eq!(composers.as_array().unwrap().len(), 1);
    assert_eq!(composers[0]["name"], "Unused Composer");
}

// Suspect values

#[test]
fn suspect_values_judges_each_value_and_changes_nothing() {
    let library = Library::new();
    // ZMODIFIED: 800000000 is in 2026, 700000000 is in 2023 (before the first version)
    library.execute(
        "INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZMODIFIED, ZKEY, ZRATING,
                            ZDIFFICULTY) VALUES
           (101, 6, 1, 'a.pdf', 'Cb', 800000000, 100, NULL, NULL),
           (102, 6, 1, 'b.pdf', 'Cb, old', 700000000, 100, NULL, NULL),
           (103, 6, 1, 'c.pdf', 'Bb', 800000000, 700, NULL, NULL),
           (104, 6, 1, 'd.pdf', 'Bb, old', 700000000, 700, NULL, NULL),
           (105, 6, 1, 'e.pdf', 'E is safe', 800000000, 310, 31, 41),
           (106, 6, 1, 'f.pdf', 'No key', 800000000, 130, NULL, NULL),
           (107, 6, 1, 'g.pdf', 'No row', 800000000, 0, 5, 0),
           (108, 6, 1, 'h.pdf', 'Wrong type', 800000000, NULL, 31, 32);
         INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZSCORE, ZKEY)
           VALUES (109, 5, 1, 'a.pdf', 'Mark', 101, 401);
         -- A rating row with the ID 3 that holds the value 2
         INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, ZVALUE5) VALUES (3, 15, 1, 2);
         INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZMODIFIED, ZRATING)
           VALUES (110, 6, 1, 'i.pdf', 'Other rating', 800000000, 3);",
    );
    let before = library.bytes();

    let found = library
        .run(&["fixes", "suspect-values", "--all", "--json"])
        .json();
    let mut found: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let text = |key: &str| s[key].as_str().unwrap_or("-").to_string();
            format!(
                "{} {} {} {} | {} | {} | {}",
                s["id"],
                text("kind"),
                text("field"),
                s["stored"],
                text("reads_as"),
                text("intended"),
                text("confidence")
            )
        })
        .collect();
    found.sort();
    assert_eq!(
        found,
        [
            "1 score key 110 | C Major | C# or Db Major | possible",
            "101 score key 100 | Cb Major | C Major | very-probable",
            "102 score key 100 | Cb Major | C Major | possible",
            "103 score key 700 | Bb Major | B Major | possible",
            "104 score key 700 | Bb Major | B Major | unlikely",
            "106 score key 130 | not a key | - | certain",
            "107 score rating 5 | broken link | 5 | certain",
            "108 score difficulty 32 | broken link | - | certain",
            "109 bookmark key 401 | Fb Minor | F Minor | very-probable",
            "110 score rating 3 | 2 | 3 | possible",
        ]
    );

    let text = library.run(&["fixes", "suspect-values"]);
    assert!(text.ok, "{}", text.stderr);
    for part in [
        "3 certain",
        "2 very probable",
        "4 possible",
        "1 unlikely value(s) not shown",
        "This command changed no data.",
    ] {
        assert!(text.stdout.contains(part), "{}", text.stdout);
    }
    assert!(library.bytes() == before);
}

#[test]
fn suspect_values_in_a_clean_library() {
    let library = Library::new();
    library.execute("UPDATE ZITEM SET ZKEY = 310 WHERE Z_PK = 1");
    let text = library.run(&["fixes", "suspect-values"]).stdout;
    assert!(text.starts_with("No suspect values found."), "{text}");
    let json = library.run(&["fixes", "suspect-values", "--json"]).json();
    assert_eq!(json, serde_json::json!([]));
}

#[test]
fn suspect_values_with_a_damaged_date() {
    let library = Library::new();
    library.execute(
        "INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZMODIFIED, ZKEY) VALUES
           (101, 6, 1, 'a.pdf', 'Large', 1e20, 100),
           (102, 6, 1, 'b.pdf', 'Infinite', 9e999, 100),
           (103, 6, 1, 'c.pdf', 'Negative', -9e999, 100);",
    );
    let found = library
        .run(&["fixes", "suspect-values", "--all", "--json"])
        .json();
    for id in [101, 102, 103] {
        let suspect = found.as_array().unwrap().iter().find(|s| s["id"] == id);
        assert!(suspect.unwrap()["modified"].is_null(), "{found}");
    }
    assert!(library.run(&["fixes", "suspect-values", "--all"]).ok);
}

#[test]
fn suspect_values_with_a_row_that_has_no_value() {
    let library = Library::new();
    library.execute(
        "INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT) VALUES (4, 15, 1), (50, 15, 1), (2, 11, 1);
         INSERT INTO ZITEM (Z_PK, Z_ENT, Z_OPT, ZPATH, ZTITLE, ZMODIFIED, ZRATING, ZDIFFICULTY)
           VALUES (101, 6, 1, 'a.pdf', 'Low ID', 800000000, 4, 2),
                  (102, 6, 1, 'b.pdf', 'Old versions stored no 50', 800000000, 50, NULL);
         UPDATE ZITEM SET ZKEY = NULL WHERE Z_PK = 1;",
    );
    let found = library
        .run(&["fixes", "suspect-values", "--all", "--json"])
        .json();
    let found: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["id"].as_i64().unwrap(),
                s["field"].as_str().unwrap(),
                s["reads_as"].as_str().unwrap(),
                s["confidence"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (101, "rating", "no value", "possible"),
            (101, "difficulty", "no value", "possible"),
        ]
    );
}
