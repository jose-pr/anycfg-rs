//! TOML edited in place: what an edit names changes, and every other byte stays.
#![cfg(feature = "edit")]

use anycfg::{Document, Error};
use serde::Serialize;

/// The settings `text` holds, read by another parser than the one that edits.
fn table(text: &str) -> toml::Table {
    toml::from_str(text).expect("TOML")
}

fn edited(text: &str, edit: impl FnOnce(&mut Document) -> Result<(), Error>) -> String {
    let mut document = Document::parse(text).expect("TOML");
    edit(&mut document).expect("edited");
    let out = document.to_text().expect("says what was meant");
    table(out.trim_start_matches('\u{feff}'));
    out
}

const PERSON: &str = "\
# my app.cfg
[appearance]
mode = \"dark\"   # night owl
look = \"plain\"

# who may connect
[host.agents.a] # the first
kind = \"k\"
accounts = [\"x\"]

[usage]
warn = 800
";

#[test]
fn a_set_table_changes_its_keys_and_leaves_every_other_byte() {
    let out = edited(PERSON, |document| {
        document.set(
            &["appearance"],
            &table("mode = \"light\"\nlook = \"plain\"\n"),
        )
    });
    assert_eq!(
        out,
        PERSON.replace("mode = \"dark\"   #", "mode = \"light\"   #")
    );
}

#[test]
fn a_key_the_new_table_lacks_goes_and_one_it_has_is_added_where_the_table_is() {
    let out = edited(PERSON, |document| {
        document.set(&["appearance"], &table("look = \"plain\"\ndensity = 2\n"))
    });
    assert_eq!(
        out,
        PERSON.replace(
            "mode = \"dark\"   # night owl\nlook = \"plain\"\n",
            "look = \"plain\"\ndensity = 2\n"
        )
    );
}

#[test]
fn one_key_is_set_by_its_path() {
    let out = edited(PERSON, |document| {
        document.set(&["usage", "warn"], &900)?;
        document.set(&["usage", "at"], "noon")
    });
    assert_eq!(
        out,
        PERSON.replace("warn = 800\n", "warn = 900\nat = \"noon\"\n")
    );
}

#[test]
fn a_table_the_file_lacks_is_added_after_the_others_whatever_the_file_ends_with() {
    for text in [
        PERSON,
        "[a]\nx = 1",
        "",
        "# only a comment\n",
        "# only a comment",
    ] {
        let out = edited(text, |document| document.set(&["new"], &table("k = 1\n")));
        assert!(out.starts_with(text), "{out}");
        assert_eq!(table(&out)["new"]["k"].as_integer(), Some(1), "{out}");
        assert!(out.trim_end().ends_with("[new]\nk = 1"), "{out}");
        // A last line without an ending is how the person leaves a file.
        let ends = text.is_empty() || text.ends_with('\n');
        assert_eq!(out.ends_with('\n'), ends, "{out}");
    }
}

#[test]
fn a_table_made_under_tables_the_file_has_is_a_header_of_its_own_beside_them() {
    let out = edited(PERSON, |document| {
        document.merge(
            &["host", "pools", "p"],
            &table("standard = \"s\"\naccounts = [\"a\", \"b\"]\n"),
        )
    });
    assert_eq!(
        out,
        format!("{PERSON}\n[host.pools.p]\nstandard = \"s\"\naccounts = [\"a\", \"b\"]\n")
    );
}

#[test]
fn a_name_is_quoted_only_when_it_has_to_be_and_found_again_as_written() {
    for name in [
        "plain-1_x",
        "a b",
        "a.b",
        "café",
        "naïve \"one\"",
        "日本",
        "",
    ] {
        let path = ["host", "accounts", name];
        let out = edited("[host]\n", |document| {
            document.merge(&path, &table("kind = \"k\"\n"))
        });
        assert_eq!(
            table(&out)["host"]["accounts"][name]["kind"].as_str(),
            Some("k"),
            "{name}: {out}"
        );
        let again = edited(&out, |document| {
            document.merge(&path, &table("other = 1\n"))
        });
        let read = table(&again);
        assert_eq!(
            read["host"]["accounts"].as_table().map(toml::Table::len),
            Some(1),
            "{name}: {again}"
        );
        assert_eq!(
            read["host"]["accounts"][name]["other"].as_integer(),
            Some(1),
            "{name}: {again}"
        );
    }
    let plain = edited("", |document| {
        document.merge(&["host", "accounts", "work"], &table("k = 1\n"))
    });
    assert_eq!(plain, "[host.accounts.work]\nk = 1\n");
}

#[test]
fn a_header_with_a_comment_or_spaces_is_found_and_edited_not_added_again() {
    let text = "[ host . agents . a ]   # mine\nkind = \"k\"\n";
    let out = edited(text, |document| {
        document.merge(&["host", "agents", "a"], &table("accounts = [\"x\"]\n"))
    });
    assert_eq!(out, format!("{text}accounts = [\"x\"]\n"));
}

#[test]
fn removing_a_table_takes_the_blank_line_before_it_and_nothing_else() {
    let out = edited(PERSON, |document| {
        assert!(document.remove(&["host", "agents", "a"])?);
        Ok(())
    });
    assert_eq!(
        out,
        "# my app.cfg\n[appearance]\nmode = \"dark\"   # night owl\nlook = \"plain\"\n\n[usage]\nwarn = 800\n"
    );
    let same = edited(PERSON, |document| {
        assert!(!document.remove(&["host", "agents", "none"])?);
        assert!(!document.remove(&["nothing", "here"])?);
        assert!(!document.remove(&[])?);
        Ok(())
    });
    assert_eq!(same, PERSON);
}

#[test]
fn a_table_with_no_header_goes_with_the_last_thing_in_it_and_is_kept_when_set_empty() {
    for text in ["[a.b.c]\nx = 1\n", "a.b.c = 1\n", "[a.b]\n[z]\n"] {
        let out = edited(text, |document| {
            document.remove(&["a", "b", "c"])?;
            document.remove(&["a", "b"]).map(drop)
        });
        assert!(!out.contains('a'), "{out}");
        let empty = edited(text, |document| document.set(&["a"], &table("")));
        assert_eq!(table(&empty)["a"].as_table().map(toml::Table::len), Some(0));
    }
    let shown = edited("[a]\n[a.b]\nx = 1\n", |document| {
        document.remove(&["a", "b", "x"])?;
        document.remove(&["a", "b"]).map(drop)
    });
    assert_eq!(shown, "[a]\n");
}

#[test]
fn a_key_is_taken_out_with_its_own_comment() {
    let text = "[t]\n# about a\na = 1 # one\nb = 2\n";
    let out = edited(text, |document| {
        assert!(document.remove(&["t", "a"])?);
        assert!(!document.remove(&["t", "a"])?);
        Ok(())
    });
    assert_eq!(out, "[t]\nb = 2\n");
}

#[test]
fn a_comment_that_stands_apart_stays_when_what_follows_it_goes() {
    let text = "# the file\n\n# about t\n[t]\n# a group\n\n# about a\na = 1\n\n[u]\nb = 2\n";
    let gone = |path: &[&str]| {
        edited(text, |document| {
            assert!(document.remove(path)?);
            Ok(())
        })
    };
    assert_eq!(gone(&["t"]), "# the file\n\n[u]\nb = 2\n");
    assert_eq!(
        gone(&["t", "a"]),
        "# the file\n\n# about t\n[t]\n# a group\n\n[u]\nb = 2\n"
    );
    let last = "[t]\na = 1\n\n# a group\n\n# about u\n[u]\nb = 2\n";
    let out = edited(last, |document| document.remove(&["u"]).map(drop));
    assert_eq!(out, "[t]\na = 1\n\n# a group\n\n");
    let keys = "# a group\n\n# about a\na = 1\nb = 2\n";
    let out = edited(keys, |document| document.remove(&["a"]).map(drop));
    assert_eq!(out, "# a group\n\nb = 2\n");
}

#[test]
fn a_value_where_a_table_is_wanted_is_refused_by_name() {
    let mut document = Document::parse("[host]\nagents = 3\n").expect("TOML");
    for error in [
        document
            .merge(&["host", "agents", "a"], &table("k = 1\n"))
            .expect_err("refused"),
        document
            .remove(&["host", "agents", "a"])
            .expect_err("refused"),
    ] {
        assert!(matches!(&error, Error::NotATable { path } if path == "host.agents"));
        assert_eq!(error.to_string(), "`host.agents` is a value, not a table");
    }
    assert_eq!(document.to_text().unwrap(), "[host]\nagents = 3\n");
}

#[test]
fn nested_tables_arrays_and_numbers_are_written_as_the_value_they_are() {
    let value = table(
        "kind = \"k\"\nn = 3\nf = 1.5\nok = true\nlist = [1, 2]\nmixed = [{ a = 1 }]\nlong = \"a\\nb\"\n[settings]\ndeep = \"yes\"\n[settings.more]\nx = 1\n",
    );
    for text in ["", "[other]\r\nx = 1\r\n"] {
        let out = edited(text, |document| document.set(&["secrets"], &value));
        assert_eq!(table(&out)["secrets"].as_table(), Some(&value), "{out}");
    }
}

#[test]
fn what_is_equal_is_left_as_the_person_spelled_it() {
    let text = "[t]\nbig = 0x10   # hex\nname = 'single'\nlist = [ 1,2 ]\nin = { a=1 }\n";
    let out = edited(text, |document| {
        document.set(
            &["t"],
            &table("big = 16\nname = \"single\"\nlist = [1, 2]\nin = { a = 1 }\n"),
        )
    });
    assert_eq!(out, text);
}

#[test]
fn a_date_stays_as_written_when_set_to_its_text() {
    let text = "[t]\nwhen = 2024-05-01T10:00:00Z   # when\n";
    let out = edited(text, |document| {
        document.set(&["t", "when"], "2024-05-01T10:00:00Z")
    });
    assert_eq!(out, text);
    let date = table("when = 2025-01-02\n");
    let out = edited(text, |document| document.merge(&["t"], &date));
    assert_eq!(out, "[t]\nwhen = 2025-01-02   # when\n");
}

#[test]
fn a_value_toml_cannot_hold_is_refused_and_changes_nothing() {
    #[derive(Serialize)]
    struct Holds<T> {
        first: u8,
        value: T,
    }
    fn why<T: Serialize>(value: T) -> String {
        let mut document = Document::parse("[t]\nx = 1\n").expect("TOML");
        let error = document
            .set(&["t"], &Holds { first: 1, value })
            .expect_err("refused");
        assert_eq!(document.to_text().unwrap(), "[t]\nx = 1\n");
        error.to_string()
    }
    let refused = "could not serialize toml configuration: ";
    assert_eq!(why(()), format!("{refused}a null is no setting"));
    assert_eq!(why([None::<u8>]), format!("{refused}a null is no setting"));
    assert_eq!(
        why(u64::MAX),
        format!("{refused}an integer is beyond 64 bits")
    );
    assert_eq!(
        why(std::collections::BTreeMap::from([((), 1)])),
        format!("{refused}a key is not text")
    );
    let mut document = Document::parse("").expect("TOML");
    for error in [document.set(&[], &1), document.merge(&["t"], &1)] {
        assert!(matches!(error, Err(Error::Serialize { .. })), "{error:?}");
    }
}

#[test]
fn an_absent_option_is_a_key_the_table_does_not_have() {
    #[derive(Serialize)]
    struct Entry {
        name: Option<&'static str>,
        size: Option<u8>,
    }
    let out = edited("[t]\nname = \"a\"\nsize = 1\n", |document| {
        document.set(
            &["t"],
            &Entry {
                name: None,
                size: Some(1),
            },
        )
    });
    assert_eq!(out, "[t]\nsize = 1\n");
}

#[test]
fn a_first_key_and_a_first_table_go_below_what_opens_the_file() {
    for (text, wanted) in [
        ("#!toml\n[a]\nx = 1\n", "#!toml\nk = 1\n\n[a]\nx = 1\n"),
        ("\u{feff}#!toml\r\n", "\u{feff}#!toml\r\nk = 1\n"),
        ("#!toml", "#!toml\nk = 1\n"),
        ("# the file\n", "# the file\nk = 1\n"),
        (
            "# the file\n\n# about a\n[a]\nx = 1\n",
            "# the file\n\nk = 1\n\n# about a\n[a]\nx = 1\n",
        ),
    ] {
        let out = edited(text, |document| document.set(&["k"], &1));
        assert_eq!(out, wanted);
    }
    let out = edited("#!toml\n[a]\nx = 1\n", |document| {
        document.remove(&["a"]).map(drop)
    });
    assert_eq!(out, "#!toml\n");
}

/// Files a person or a program could have left, each hard on an editor in its own way.
const AWKWARD: [&str; 21] = [
    PERSON,
    "",
    "[x]\nk = 1",
    "\u{feff}[x]\nk = 1\n",
    "# a\r\n[x] # c\r\nk = 1 # d\r\nl = [\r\n 1, # one\r\n]\r\n\r\n[y]\r\ns = '''\r\na\r\nb'''\r\n",
    "[x]\r\nk = 1\nj = 2\r\n\n[y]\r\nk = 1\n",
    "a.b = 1\na.c = 2\n[z]\nk = 1\n[z.q]\nk = 2\n[m]\n",
    "[z.q]\nk = 2\n\n# later\n[z]\nk = 1\n",
    "[[l]]\na = 1\n# second\n[[l]]\na = 2\n[l.in]\nb = 3\n",
    "\"a b\" = 1\n'c.d' = 2\n[\"e f\".g]\nh = { i = 1, j = [ 1 , 2 ] }\n",
    "k = \"\"\"\none\ntwo\"\"\"\nj = 1e3\nn = nan\nt = 07:32:00\n\n\n# the end",
    "[x]\nk = 1\n[y]\nk = 1\n[x.w]\nk = 1\n",
    // Dotted keys of one table with another key between them.
    "a.x = 1\nb = 2\na.y = 3\n",
    COMMENTED,
    "[t]\na.x = 1\nb = 2\na.y = 3\n\n[[l]]\na.x = 1\nb = 2\na.y = 3\n[[l]]\na.x = 4\nb = 5\na.y = 6\n",
    "a.b.c = 1\nx = 2\na.b.d = 3\na.e = 4\n",
    "a.x = 1\r\nb = 2\r\na.y = 3\r\n",
    "a.x = 1\nb = \"\"\"\n[t]\na.z = 1\n\"\"\"\na.y = 3\n",
    "a.x = 1\nb.x = 2\na.y = 3\nb.y = 4\n",
    // One table's name spelled or spaced in more than one way, in keys and in headers.
    "a.x = 1\n'a' . y = 2\n  a.z=3\n[h.i]\nk = 1\n[ 'h' . j ] # j\nk = 2\n[[ h . l ]]\n[[h.l]]\n",
    "v = { a.x = 1, b = 2, a.y = 3 }\nw = [ { c.d = 1, e = 2, c . f = 3 } ]\ns = {\n  a.x = 1, # one\n  b = 2,\n  a.y = 3, # three\n}\n",
];

/// Dotted keys apart, with a comment above and beside each line.
const COMMENTED: &str = "\
# above x
a.x = 1 # beside x
# above b
b = 2 # beside b
# above y
a.y = 3 # beside y
";

/// The path of every value and table in `held`.
fn paths(held: &toml::Table, under: &[String], out: &mut Vec<(Vec<String>, toml::Value)>) {
    for (key, value) in held {
        let mut path = under.to_vec();
        path.push(key.clone());
        if let Some(inner) = value.as_table() {
            paths(inner, &path, out);
        }
        out.push((path, value.clone()));
    }
}

#[test]
fn a_file_left_alone_set_to_itself_or_changed_and_put_back_keeps_every_byte() {
    for text in AWKWARD {
        assert_eq!(edited(text, |_| Ok(())), text);
        let whole = table(text.trim_start_matches('\u{feff}'));
        assert_eq!(edited(text, |document| document.set(&[], &whole)), text);
        let mut all = Vec::new();
        paths(&whole, &[], &mut all);
        for (path, value) in all {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            assert_eq!(edited(text, |document| document.set(&path, &value)), text);
            let Some(number) = value.as_integer() else {
                continue;
            };
            let out = edited(text, |document| document.set(&path, &(number + 1)));
            let differ = out
                .split_inclusive('\n')
                .zip(text.split_inclusive('\n'))
                .filter(|(new, old)| new != old)
                .count();
            assert_eq!(differ, 1, "{path:?} in {text:?}: {out:?}");
            assert_eq!(edited(&out, |document| document.set(&path, &value)), text);
        }
    }
}

#[test]
fn any_key_or_table_is_removed_and_the_rest_says_what_it_did() {
    for text in AWKWARD {
        let whole = table(text.trim_start_matches('\u{feff}'));
        let mut all = Vec::new();
        paths(&whole, &[], &mut all);
        for (path, _) in all {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            // `edited` checks the values; here, that no line is made or changed.
            let out = edited(text, |document| {
                assert!(document.remove(&path)?);
                Ok(())
            });
            if text.contains('{') {
                continue;
            }
            let mut old = text.trim_start_matches('\u{feff}').lines();
            let rest = out.trim_start_matches('\u{feff}');
            for line in rest.lines().filter(|line| !line.trim().is_empty()) {
                assert!(
                    old.any(|held| held == line),
                    "{path:?}: {line:?} in {out:?}"
                );
            }
        }
    }
}

#[test]
fn a_new_line_ends_as_the_files_lines_do() {
    let out = edited("[x]\r\nk = 1\r\n", |document| {
        document.set(&["x", "text"], "one\ntwo \"q\" \\ \u{1}")?;
        document.set(&["y"], &table("k = 1\n"))
    });
    assert_eq!(
        out,
        "[x]\r\nk = 1\r\ntext = \"one\\ntwo \\\"q\\\" \\\\ \\u0001\"\r\n\r\n[y]\r\nk = 1\r\n"
    );
}

#[test]
fn a_failed_read_says_where_and_quotes_nothing() {
    let error = Document::parse("#!toml\n[a]\nk = secretword\n").expect_err("not TOML");
    let shown = format!("{error} {error:?}");
    assert!(shown.contains("line 3, column 5"), "{shown}");
    assert!(!shown.contains("secretword"), "{shown}");
}

#[test]
fn renaming_a_table_keeps_comments_subtables_and_foreign_tables_in_place() {
    let text = "\
# about old
[old] # header
# inside old
a = 1 # beside a

# foreign
[other]
b = 2

# sub-table after foreign
[old.sub]
c = 3
";
    let out = edited(text, |document| {
        assert!(document.rename(&["old"], "new")?);
        Ok(())
    });
    assert_eq!(
        out,
        "\
# about old
[new] # header
# inside old
a = 1 # beside a

# foreign
[other]
b = 2

# sub-table after foreign
[new.sub]
c = 3
"
    );

    let implicit = "# deep\n[a.b.c]\nx = 1\n\n[other]\ny = 2\n";
    let out = edited(implicit, |document| {
        assert!(document.rename(&["a", "b"], "mid")?);
        Ok(())
    });
    assert_eq!(out, "# deep\n[a.mid.c]\nx = 1\n\n[other]\ny = 2\n");
}

#[test]
fn renaming_dotted_keys_keeps_every_neighbour_and_other_segment() {
    let single = "home.path = 1 # keep\n";
    assert_eq!(
        edited(single, |document| {
            assert!(document.rename(&["home"], "work")?);
            Ok(())
        }),
        "work.path = 1 # keep\n"
    );
    assert_eq!(
        edited(single, |document| {
            assert!(document.rename(&["home", "path"], "dir")?);
            Ok(())
        }),
        "home.dir = 1 # keep\n"
    );

    let several = "first = 0\nhome.path = 1\nhome.user = \"a\"\nlast = 2\n";
    assert_eq!(
        edited(several, |document| {
            assert!(document.rename(&["home"], "work")?);
            Ok(())
        }),
        "first = 0\nwork.path = 1\nwork.user = \"a\"\nlast = 2\n"
    );
    assert_eq!(
        edited(several, |document| {
            assert!(document.rename(&["home", "path"], "dir")?);
            Ok(())
        }),
        "first = 0\nhome.dir = 1\nhome.user = \"a\"\nlast = 2\n"
    );

    let middle = "a . b . c = 1\na . b . d = 2\n";
    assert_eq!(
        edited(middle, |document| {
            assert!(document.rename(&["a", "b"], "x")?);
            Ok(())
        }),
        "a . x . c = 1\na . x . d = 2\n"
    );
}

#[test]
fn renaming_an_inline_table_and_a_key_in_it_keeps_order_and_formatting() {
    let text = "[t]\nfirst = 0\nbox = { a = 1, 'keep' = 2, c = 3 } # inline\nlast = 4\n";
    assert_eq!(
        edited(text, |document| {
            assert!(document.rename(&["t", "box"], "bag")?);
            Ok(())
        }),
        "[t]\nfirst = 0\nbag = { a = 1, 'keep' = 2, c = 3 } # inline\nlast = 4\n"
    );
    assert_eq!(
        edited(text, |document| {
            assert!(document.rename(&["t", "box", "a"], "alpha")?);
            Ok(())
        }),
        "[t]\nfirst = 0\nbox = { alpha = 1, 'keep' = 2, c = 3 } # inline\nlast = 4\n"
    );
}

#[test]
fn renaming_an_array_of_tables_renames_every_header_and_subtable() {
    let text = "\
# entries
[[item]]
a = 1

[other]
x = 0

# second entry
[[item]]
a = 2
[item.extra]
b = 3
";
    let out = edited(text, |document| {
        assert!(document.rename(&["item"], "entry")?);
        Ok(())
    });
    assert_eq!(
        out,
        "\
# entries
[[entry]]
a = 1

[other]
x = 0

# second entry
[[entry]]
a = 2
[entry.extra]
b = 3
"
    );
}

#[test]
fn renaming_a_plain_key_keeps_its_order_and_comments_including_first_and_last() {
    let text = "# top\nfirst = 1 # one\n# middle\nmid = 2 # two\nlast = 3 # three";
    let out = edited(text, |document| {
        assert!(document.rename(&["first"], "alpha")?);
        assert!(document.rename(&["mid"], "beta")?);
        assert!(document.rename(&["last"], "omega")?);
        Ok(())
    });
    assert_eq!(
        out,
        "# top\nalpha = 1 # one\n# middle\nbeta = 2 # two\nomega = 3 # three"
    );
}

#[test]
fn renaming_in_crlf_text_keeps_every_line_ending() {
    let text = "# header\r\n[old] # c\r\nk = 1 # d\r\nj = 2\r\n\r\n[old.sub]\r\nm = 3\r\n";
    let out = edited(text, |document| {
        assert!(document.rename(&["old", "k"], "first")?);
        assert!(document.rename(&["old"], "new")?);
        Ok(())
    });
    assert_eq!(
        out,
        "# header\r\n[new] # c\r\nfirst = 1 # d\r\nj = 2\r\n\r\n[new.sub]\r\nm = 3\r\n"
    );
}

#[test]
fn renaming_quotes_only_when_needed_and_discards_old_quoting() {
    let text = "'old' = 1\n'a.b' = 2\nplain = 3\n";
    let out = edited(text, |document| {
        assert!(document.rename(&["old"], "bare")?);
        assert!(document.rename(&["a.b"], "c.d")?);
        assert!(document.rename(&["plain"], "with space")?);
        Ok(())
    });
    assert_eq!(out, "bare = 1\n\"c.d\" = 2\n\"with space\" = 3\n");

    let same = "'old' = 1\n";
    assert_eq!(
        edited(same, |document| {
            assert!(document.rename(&["old"], "old")?);
            Ok(())
        }),
        same
    );
}

#[test]
fn renaming_refuses_a_taken_name_or_a_value_on_the_way_and_changes_nothing() {
    let text = "[server]\nhost = \"secret-host\"\nport = 80\n";
    let mut document = Document::parse(text).expect("TOML");
    let error = document
        .rename(&["server", "host"], "port")
        .expect_err("taken");
    assert!(matches!(&error, Error::AlreadyExists { path } if path == "server.port"));
    assert_eq!(error.to_string(), "`server.port` already exists");
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains("secret-host"), "{shown}");
    assert!(!shown.contains("80"), "{shown}");
    assert_eq!(document.to_text().unwrap(), text);

    let error = document
        .rename(&["server", "host", "sub"], "other")
        .expect_err("not a table");
    assert!(matches!(&error, Error::NotATable { path } if path == "server.host"));
    assert_eq!(error.to_string(), "`server.host` is a value, not a table");
    assert_eq!(document.to_text().unwrap(), text);

    assert!(!document.rename(&[], "root").unwrap());
    assert!(!document.rename(&["server", "missing"], "port").unwrap());
    assert!(!document.rename(&["missing", "key"], "other").unwrap());
    assert_eq!(document.to_text().unwrap(), text);
}

#[test]
fn a_rename_can_be_followed_by_set_remove_and_another_rename() {
    let text = "[old]\nport = 80 # keep\nflag = true\n[old.tls]\non = false\n";
    let out = edited(text, |document| {
        assert!(document.rename(&["old"], "server")?);
        document.set(&["server", "port"], &443)?;
        assert!(document.remove(&["server", "flag"])?);
        assert!(document.rename(&["server", "tls"], "security")?);
        document.set(&["server", "security", "on"], &true)?;
        assert!(document.rename(&["server"], "http")?);
        Ok(())
    });
    assert_eq!(
        out,
        "[http]\nport = 443 # keep\n[http.security]\non = true\n"
    );
}

/// Applies the same rename to a `toml::Table` to compare against the re-parsed document.
fn rename_in_expected(held: &mut toml::Table, path: &[&str], name: &str) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut table = held;
    for key in parents {
        table = table
            .get_mut(*key)
            .and_then(toml::Value::as_table_mut)
            .expect("parent table");
    }
    if let Some(value) = table.remove(*last) {
        table.insert(name.to_owned(), value);
    }
}

/// Compares two `toml::Value`s treating `NaN` floats as equal by bit pattern.
fn same_value(one: &toml::Value, two: &toml::Value) -> bool {
    match (one, two) {
        (toml::Value::Float(a), toml::Value::Float(b)) => a.to_bits() == b.to_bits(),
        (toml::Value::Array(a), toml::Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_value(x, y))
        }
        (toml::Value::Table(a), toml::Value::Table(b)) => same_table(a, b),
        _ => one == two,
    }
}

fn same_table(one: &toml::Table, two: &toml::Table) -> bool {
    one.len() == two.len()
        && one
            .iter()
            .all(|(key, value)| two.get(key).is_some_and(|other| same_value(value, other)))
}

#[test]
fn any_key_or_table_is_renamed_and_the_rest_says_what_it_did() {
    for text in AWKWARD {
        let whole = table(text.trim_start_matches('\u{feff}'));
        let mut all = Vec::new();
        paths(&whole, &[], &mut all);
        for (path, _) in all {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            let last = *path.last().unwrap();
            // Renaming to itself changes no byte.
            let same = edited(text, |document| {
                assert!(document.rename(&path, last)?);
                Ok(())
            });
            assert_eq!(same, text, "{path:?} in {text:?}");

            for target in ["renamed_key", "re named"] {
                let mut expected = whole.clone();
                rename_in_expected(&mut expected, &path, target);
                let out = edited(text, |document| {
                    assert!(document.rename(&path, target)?);
                    Ok(())
                });
                assert!(
                    same_table(&table(out.trim_start_matches('\u{feff}')), &expected),
                    "{path:?} -> {target} in {text:?}: {out:?}"
                );

                // Renaming back restores the original value, and every byte unless the old key used
                // non-default quoting.
                let mut new_path = path.clone();
                *new_path.last_mut().unwrap() = target;
                let back = edited(&out, |document| {
                    assert!(document.rename(&new_path, last)?);
                    Ok(())
                });
                assert!(
                    same_table(&table(back.trim_start_matches('\u{feff}')), &whole),
                    "{new_path:?} -> {last} in {text:?}: {back:?}"
                );
                if !text.contains(&format!("'{last}'")) {
                    assert_eq!(back, text, "{new_path:?} -> {last} in {text:?}: {back:?}");
                }
            }
        }
    }
}

/// `text` after `edit`, against `wanted`, whole.
#[track_caller]
fn gives(text: &str, wanted: &str, edit: impl FnOnce(&mut Document) -> Result<(), Error>) {
    assert_eq!(edited(text, edit), wanted);
}

#[test]
fn a_key_between_dotted_keys_is_set_where_it_stands() {
    gives(
        COMMENTED,
        &COMMENTED.replace("b = 2", "b = 20"),
        |document| document.set(&["b"], &20),
    );
    gives(
        COMMENTED,
        &COMMENTED.replace("a.y = 3", "a.y = 30"),
        |document| document.set(&["a", "y"], &30),
    );
}

#[test]
fn a_new_dotted_key_goes_after_the_last_of_its_table() {
    gives(COMMENTED, &format!("{COMMENTED}a.z = 4\n"), |document| {
        document.set(&["a", "z"], &4)
    });
    gives(
        "a.x = 1\nb = 2\na.y = 3\nc = 4\n",
        "a.x = 1\nb = 2\na.y = 3\na.z = 5\nc = 4\n",
        |document| document.set(&["a", "z"], &5),
    );
    // A new key of the table that holds them goes after all it has.
    gives(COMMENTED, &format!("{COMMENTED}c = 4\n"), |document| {
        document.set(&["c"], &4)
    });
    gives(
        "[t]\na.b.c = 1\nx = 2\na.b.d = 3\na.e = 4\n",
        "[t]\na.b.c = 1\nx = 2\na.b.d = 3\na.b.f = 5\na.e = 4\n",
        |document| document.set(&["t", "a", "b", "f"], &5),
    );
    // A table whose keys are all replaced keeps its place.
    gives("a.x = 1\nb = 2\n", "a.y = 3\nb = 2\n", |document| {
        document.set(&["a"], &table("y = 3\n"))
    });
}

#[test]
fn removing_a_dotted_key_leaves_the_others_where_they_stand() {
    gives(
        COMMENTED,
        "# above b\nb = 2 # beside b\n# above y\na.y = 3 # beside y\n",
        |document| document.remove(&["a", "x"]).map(drop),
    );
    gives(COMMENTED, "# above b\nb = 2 # beside b\n", |document| {
        document.remove(&["a"]).map(drop)
    });
}

#[test]
fn a_comment_that_stands_apart_stays_between_the_keys_it_stood_between() {
    let text = "# group\n\n# about x\na.x = 1\nb = 2\na.y = 3\n\n# more\n\na.z = 4\nc = 5\n";
    gives(
        text,
        "# group\n\nb = 2\na.y = 3\n\n# more\n\na.z = 4\nc = 5\n",
        |document| document.remove(&["a", "x"]).map(drop),
    );
    gives(
        text,
        "# group\n\n# about x\na.x = 1\nb = 2\na.y = 3\n\n# more\n\nc = 5\n",
        |document| document.remove(&["a", "z"]).map(drop),
    );
    gives(text, "# group\n\nb = 2\n\n# more\n\nc = 5\n", |document| {
        document.remove(&["a"]).map(drop)
    });
    gives(
        text,
        "# group\n\nb = 2\n\n# more\n\nc = 5\nd = 6\n",
        |document| {
            document.remove(&["a"])?;
            document.set(&["d"], &6)
        },
    );
    // Taken out with the table or the value it is in.
    gives(
        "a = 1\n[d]\nc.a = 1\nb.d = 2\n# in d\n\nc.c = 3\n",
        "a = 1\n",
        |document| document.remove(&["d"]).map(drop),
    );
    gives(
        "x = { a.x = 1,\n# in x\n\nb = 2, a.y = 3 }\ny = 1\n",
        "y = 1\n",
        |document| document.remove(&["x"]).map(drop),
    );
    // With nothing after it, it stays before the next table.
    gives(
        "[t]\na.x = 1\nb = 1\n# group\n\na.y = 2\n[u]\n",
        "[t]\na.x = 1\nb = 1\n# group\n\n[u]\n",
        |document| document.remove(&["t", "a", "y"]).map(drop),
    );
}

#[test]
fn renaming_a_dotted_table_keeps_each_key_where_and_as_it_was() {
    gives(COMMENTED, &COMMENTED.replace("a.", "z."), |document| {
        document.rename(&["a"], "z").map(drop)
    });
    gives(
        "a.x = 1\n'a' . y = 2\nb = 3\n",
        "z.x = 1\nz . y = 2\nb = 3\n",
        |document| document.rename(&["a"], "z").map(drop),
    );
    gives(
        "[h.i]\n[ 'h' . j ] # j\n[[ h . l ]]\n",
        "[g.i]\n[ g . j ] # j\n[[ g . l ]]\n",
        |document| document.rename(&["h"], "g").map(drop),
    );
}

#[test]
fn an_inline_tables_dotted_keys_keep_their_order_when_it_is_edited() {
    let text = "v = { a.x = 1, b = 2, a.y = 3 }\n";
    gives(text, "v = { a.x = 1, b = 20, a.y = 3 }\n", |document| {
        document.set(&["v", "b"], &20)
    });
    gives(text, "v = { b = 2, a.y = 3 }\n", |document| {
        document.remove(&["v", "a", "x"]).map(drop)
    });
    gives(text, "v = { z.x = 1, b = 2, z.y = 3 }\n", |document| {
        document.rename(&["v", "a"], "z").map(drop)
    });
    let out = edited(text, |document| document.set(&["v", "a", "z"], &4));
    assert!(
        out.starts_with("v = { a.x = 1, b = 2, a.y = 3 , a.z"),
        "{out}"
    );

    let lines = "s = {\n  a.x = 1, # one\n  b = 2,\n  a.y = 3, # three\n}\n";
    gives(
        lines,
        "s = {\n  a.x = 1, # one\n  b = 20,\n  a.y = 3, # three\n}\n",
        |document| document.set(&["s", "b"], &20),
    );
}

#[test]
fn texts_only_some_parsers_take_are_not_rearranged() {
    // A table a deeper header named is given a dotted key: the `toml` crate refuses it.
    let text = "[p.q.r]\nk = 1\n[p]\nz = 2\nq.w = 3\n";
    let mut document = Document::parse(text).expect("TOML");
    assert_eq!(document.to_text().expect("unchanged"), text);
    document.set(&["p", "z"], &20).expect("set");
    assert_eq!(
        document.to_text().expect("set"),
        text.replace("z = 2", "z = 20")
    );
    // A dotted key reaching into an array of tables from another header is not TOML, and the
    // parser puts it under the array: rather than move the line, no text is given.
    let document = Document::parse("[[x.l]]\n[x]\nl.d.e = 1\n").expect("taken");
    assert!(matches!(document.to_text(), Err(Error::EditMismatch)));
}

#[test]
fn a_dotted_key_keeps_its_place_through_several_edits() {
    gives(
        "a.x = 1\nb = 2\na.y = 3\n",
        "c.x = 10\nb = 2\nc.y = 3\nc.z = 4\n",
        |document| {
            document.rename(&["a"], "c")?;
            document.set(&["c", "x"], &10)?;
            document.set(&["c", "z"], &4)
        },
    );
    // A key that becomes a table takes a header of its own.
    let out = edited("a.x = 1\nb = 2\na.y = 3\n", |document| {
        document.set(&["a", "x"], &table("k = 1\n"))
    });
    assert!(out.starts_with("b = 2\na.y = 3\n\n[a.x"), "{out}");
    assert!(out.ends_with("]\nk = 1\n"), "{out}");
    // A new table is not spelled as the one removed before it was made.
    gives(
        "a.x = 1\nb = 2\na.y = 3\n[ t ]\n",
        "a.x = 1\nb = 2\na.y = 3\n\n[u]\nk = 1\n",
        |document| {
            document.remove(&["t"])?;
            document.set(&["u"], &table("k = 1\n"))
        },
    );
}

#[test]
fn a_first_table_goes_below_the_comment_that_is_the_whole_file() {
    for (text, above) in [
        ("# mine\n", "# mine\n"),
        ("\n# mine\n\n# two\n", "\n# mine\n\n# two\n"),
        ("#!toml\n# mine\n", "#!toml\n# mine\n"),
    ] {
        for (path, header) in [
            (&["desktop", "hidden"][..], "[desktop]"),
            (&["app", "desktop", "hidden"], "[app.desktop]"),
        ] {
            let one = edited(text, |document| document.set(path, &true));
            assert_eq!(one, format!("{above}\n{header}\nhidden = true\n"));
            let two = edited(text, |document| {
                document.set(path, &true)?;
                document.set(&["other", "port"], &1)
            });
            assert_eq!(two, format!("{one}\n[other]\nport = 1\n"));
            let taken = edited(&one, |document| {
                document.remove(&path[..path.len() - 1]).map(drop)
            });
            assert!(taken.starts_with(above), "{taken:?}");
        }
    }
}

#[test]
fn a_table_is_added_below_the_comment_that_ends_the_file() {
    let add = |document: &mut Document| document.set(&["vault", "attic"], &table("a = 1"));
    for (text, wanted) in [
        (
            "[vault.work]\npath = 'w'\n# later = 60\n",
            "[vault.work]\npath = 'w'\n# later = 60\n\n[vault.attic]\na = 1\n",
        ),
        // Without a line end, and apart from the last key.
        (
            "[vault.work]\npath = 'w'\n\n# later = 60",
            "[vault.work]\npath = 'w'\n\n# later = 60\n\n[vault.attic]\na = 1",
        ),
        // A file of keys alone, and one whose lines end in \r\n.
        (
            "b = 1\n# c = 2\n",
            "b = 1\n# c = 2\n\n[vault.attic]\na = 1\n",
        ),
        (
            "[vault.work]\r\nb = 1\r\n# c = 2\r\n",
            "[vault.work]\r\nb = 1\r\n# c = 2\r\n\r\n[vault.attic]\r\na = 1\r\n",
        ),
        // Dotted keys of one table with another key between them.
        (
            "[t]\na.b = 1\nc = 2\na.d = 3\n# e = 4\n",
            "[t]\na.b = 1\nc = 2\na.d = 3\n# e = 4\n\n[vault.attic]\na = 1\n",
        ),
    ] {
        gives(text, wanted, add);
    }
    // A key set in the last table stands above the comment, as before.
    gives(
        "[t]\na = 1\n# b = 2\n",
        "[t]\na = 1\nc = 3\n# b = 2\n",
        |document| document.set(&["t", "c"], &3),
    );
    // Two tables at once go below it together.
    gives(
        "[t]\na = 1\n# b = 2\n",
        "[t]\na = 1\n# b = 2\n\n[u.one]\nx = 1\n\n[u.two]\nx = 2\n",
        |document| document.set(&["u"], &table("[one]\nx = 1\n[two]\nx = 2")),
    );
    // Made and taken out again, the comment stays, and the blank line under it.
    gives(
        "[t]\na = 1\n# b = 2\n",
        "[t]\na = 1\n# b = 2\n\n",
        |document| {
            document.set(&["u"], &table("x = 1"))?;
            document.remove(&["u"]).map(|_| ())
        },
    );
}
