//! A file changed under a lock and replaced in one step.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anycfg::{Error, FileUpdate};

/// Says to a run of this program that it is a helper, and on which file.
const FILE: &str = "ANYCFG_TEST_FILE";
const COUNT: usize = 40;

fn helper(name: &str, file: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            name,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(FILE, file)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

fn add_one(update: &FileUpdate) {
    update
        .run::<_, Error>(|bytes| {
            let held: usize = std::str::from_utf8(bytes).unwrap().parse().unwrap_or(0);
            *bytes = (held + 1).to_string().into_bytes();
            Ok(())
        })
        .unwrap();
}

#[test]
#[ignore = "a helper of the tests below, which start it"]
fn helper_adds() {
    let Some(file) = std::env::var_os(FILE) else {
        return;
    };
    let update = FileUpdate::new(file).wait(Duration::from_secs(60));
    for _ in 0..COUNT {
        add_one(&update);
    }
}

#[test]
#[ignore = "a helper of the tests below, which start it"]
fn helper_holds() {
    let Some(file) = std::env::var_os(FILE) else {
        return;
    };
    let _ = FileUpdate::new(file).run::<(), Error>(|_| {
        println!("\nheld");
        loop {
            thread::sleep(Duration::from_secs(1));
        }
    });
}

#[test]
fn programs_that_change_one_file_at_once_lose_no_change() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.cfg");
    let helpers: Vec<Child> = (0..4).map(|_| helper("helper_adds", &file)).collect();
    for mut helper in helpers {
        assert!(helper.wait().unwrap().success());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), (4 * COUNT).to_string());
    let mut left: Vec<String> = fs::read_dir(folder.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, [".app.cfg.lock", "app.cfg"]);
}

#[test]
fn a_program_that_dies_holding_the_lock_holds_nobody_up() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.cfg");
    let mut holder = helper("helper_holds", &file);
    let said = BufReader::new(holder.stdout.take().unwrap())
        .lines()
        .any(|line| line.unwrap() == "held");
    assert!(said);
    let update = FileUpdate::new(&file).wait(Duration::from_millis(50));
    let error = update.run::<(), Error>(|_| Ok(())).unwrap_err();
    assert!(matches!(&error, Error::Locked { path } if *path == file));
    assert!(error.to_string().contains("app.cfg is being changed"));
    holder.kill().unwrap();
    holder.wait().unwrap();
    add_one(&update.wait(Duration::from_secs(10)));
    assert_eq!(fs::read_to_string(&file).unwrap(), "1");
}

#[test]
fn a_change_waits_for_the_one_before_it_and_sees_what_it_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.cfg");
    let (entered, has_entered) = mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(|| {
            FileUpdate::new(&file)
                .run::<_, Error>(|bytes| {
                    entered.send(()).unwrap();
                    thread::sleep(Duration::from_millis(100));
                    bytes.extend_from_slice(b"first");
                    Ok(())
                })
                .unwrap();
        });
        has_entered.recv().unwrap();
        let seen = FileUpdate::new(&file)
            .run::<_, Error>(|bytes| Ok(bytes.clone()))
            .unwrap();
        assert_eq!(seen, b"first");
    });
    let began = Instant::now();
    FileUpdate::new(&file)
        .run::<(), Error>(|_| {
            FileUpdate::new(&file)
                .without_lock()
                .run::<(), Error>(|bytes| {
                    bytes.clear();
                    bytes.extend_from_slice(b"inside");
                    Ok(())
                })
        })
        .unwrap();
    assert!(began.elapsed() < Duration::from_secs(5));
    assert_eq!(fs::read(&file).unwrap(), b"inside");
}

#[test]
fn a_refused_change_and_one_that_changes_nothing_write_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("deep").join("app.cfg");
    let update = FileUpdate::new(&file);
    update.run::<(), Error>(|_| Ok(())).unwrap();
    assert!(!file.exists());
    update
        .run::<(), Error>(|bytes| {
            bytes.extend_from_slice(b"x = 1\n");
            Ok(())
        })
        .unwrap();
    let written = fs::metadata(&file).unwrap().modified().unwrap();
    let error = update
        .run::<(), Error>(|bytes| {
            bytes.clear();
            Err(Error::NoSources)
        })
        .unwrap_err();
    assert!(matches!(error, Error::NoSources));
    update.run::<(), Error>(|_| Ok(())).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"x = 1\n");
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written);
}

#[test]
fn a_path_that_cannot_be_a_file_is_named_in_the_failure() {
    let folder = tempfile::tempdir().unwrap();
    let error = FileUpdate::new(folder.path())
        .run::<(), Error>(|_| Ok(()))
        .unwrap_err();
    assert!(matches!(&error, Error::File { path, .. } if path == folder.path()));
}

#[cfg(unix)]
#[test]
fn a_read_only_lock_file_still_excludes_other_updates() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.cfg");
    let lock = folder.path().join(".app.cfg.lock");
    fs::write(&lock, []).unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o444)).unwrap();
    let inode = fs::metadata(&lock).unwrap().ino();

    let update = FileUpdate::new(&file).wait(Duration::ZERO);
    update
        .run::<(), Error>(|bytes| {
            let error = update.run::<(), Error>(|_| Ok(())).unwrap_err();
            assert!(matches!(error, Error::Locked { path } if path == file));
            bytes.extend_from_slice(b"1");
            Ok(())
        })
        .unwrap();
    add_one(&update);
    assert_eq!(fs::read(&file).unwrap(), b"2");
    let metadata = fs::metadata(&lock).unwrap();
    assert_eq!(metadata.ino(), inode);
    assert_eq!(metadata.permissions().mode() & 0o777, 0o444);
}

#[cfg(unix)]
#[test]
fn a_new_file_is_private_when_asked_and_one_that_is_there_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    let write = |path: &std::path::Path| {
        FileUpdate::new(path)
            .private()
            .run(|bytes| {
                bytes.extend(b"a = 1\n");
                Ok::<(), Error>(())
            })
            .unwrap();
    };
    let new = folder.path().join("new.cfg");
    write(&new);
    assert_eq!(mode(&new), 0o600);

    let held = folder.path().join("held.cfg");
    fs::write(&held, "b = 1\n").unwrap();
    fs::set_permissions(&held, fs::Permissions::from_mode(0o644)).unwrap();
    write(&held);
    assert_eq!(mode(&held), 0o644);
}

#[cfg(unix)]
#[test]
fn a_link_stays_a_link_and_the_file_keeps_its_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().join("kept").join("real.cfg");
    fs::create_dir(folder.path().join("kept")).unwrap();
    fs::write(&real, "1").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    let middle = folder.path().join("middle.cfg");
    let link = folder.path().join("app.cfg");
    symlink("kept/real.cfg", &middle).unwrap();
    symlink("middle.cfg", &link).unwrap();
    add_one(&FileUpdate::new(&link));
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(fs::symlink_metadata(&middle).unwrap().is_symlink());
    assert_eq!(fs::read_to_string(&real).unwrap(), "2");
    let mode = fs::metadata(&real).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    // One lock, whichever name a program knows the file by.
    assert!(real.with_file_name(".real.cfg.lock").exists());

    let nowhere = folder.path().join("new.cfg");
    symlink("kept/made.cfg", &nowhere).unwrap();
    add_one(&FileUpdate::new(&nowhere));
    assert_eq!(
        fs::read_to_string(folder.path().join("kept/made.cfg")).unwrap(),
        "1"
    );
    let around = folder.path().join("around.cfg");
    symlink("around.cfg", &around).unwrap();
    let error = FileUpdate::new(&around)
        .run::<(), Error>(|_| Ok(()))
        .unwrap_err();
    assert!(error.to_string().contains("too many symbolic links"));
}

#[cfg(windows)]
#[test]
fn a_file_another_program_is_reading_is_replaced_once_it_lets_go() {
    use std::os::windows::fs::OpenOptionsExt;
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("app.cfg");
    fs::write(&file, "1").unwrap();
    let mut options = fs::OpenOptions::new();
    // Shared for reading alone, so nobody may rename over it.
    let reader = options.read(true).share_mode(1).open(&file).unwrap();
    thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(reader);
        });
        add_one(&FileUpdate::new(&file));
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "2");
}

#[cfg(feature = "edit")]
mod edited {
    use super::*;
    use crate::support::three_formats::formats;
    use anycfg::Options;

    #[test]
    fn a_toml_file_is_edited_and_another_format_is_left_to_be_written_whole() {
        let registry = formats().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("app.cfg");
        let update = FileUpdate::new(&file);
        let set = |document: &mut anycfg::Document| document.set(&["a", "k"], &1);
        registry.edit_file(&update, Options::new(), set).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[a]\nk = 1\n");
        fs::write(&file, "#!toml\n[a]\nk = 0 # c\n").unwrap();
        registry.edit_file(&update, Options::new(), set).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "#!toml\n[a]\nk = 1 # c\n"
        );

        for (text, said) in [
            ("#!yaml\n", "a yaml configuration cannot be edited in place"),
            (
                "#!json\n{}",
                "a json configuration cannot be edited in place",
            ),
            ("[a\n", "could not parse toml configuration at line 1"),
        ] {
            fs::write(&file, text).unwrap();
            let error = registry
                .edit_file(&update, Options::new(), set)
                .unwrap_err()
                .to_string();
            assert!(error.contains(said), "{error}");
            assert!(error.contains("app.cfg"), "{error}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        let small = Options::new().max_bytes(1);
        let error = registry.edit_file(&update, small, set).unwrap_err();
        assert!(
            matches!(&error, Error::File { cause, .. } if matches!(**cause, Error::TooLarge { limit: 1 }))
        );
    }
}

#[cfg(feature = "edit")]
mod support;
