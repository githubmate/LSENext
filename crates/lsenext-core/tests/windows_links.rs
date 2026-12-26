//! Creates real links in a temporary directory and reads them back.
#![cfg(windows)]

use lsenext_core::{
    copy_link, create_link, execute_batch, inspect_link, is_link, replace_link, source_is_dir,
    BatchLinkError, ExistingLink, LinkError, LinkKind, PickedSource,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "lsenext-links-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn dir(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn file(&self, name: &str, content: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // Removes links without entering them.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn picked(path: &Path) -> PickedSource {
    PickedSource {
        path: path.to_path_buf(),
        is_dir: source_is_dir(path).unwrap(),
    }
}

/// Proves that two names are one file: a write through one shows in the other.
fn assert_same_file(a: &Path, b: &Path) {
    let marker = format!("written through {}", a.display());
    fs::write(a, &marker).unwrap();
    assert_eq!(fs::read_to_string(b).unwrap(), marker);
}

/// Creates a symbolic link, or returns `None` when this account may not.
/// With LSENEXT_REQUIRE_SYMLINKS=1, as in CI, that is a failure instead.
fn symlink(kind: LinkKind, source: &Path, target: &Path) -> Option<PathBuf> {
    match create_link(kind, &picked(source), target) {
        Ok(path) => Some(path),
        Err(LinkError::CreateFailed { error, .. })
            if error.raw_os_error() == Some(1314)
                && std::env::var_os("LSENEXT_REQUIRE_SYMLINKS").is_none() =>
        {
            eprintln!("SKIPPED: symbolic links need Developer Mode or administrator rights");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn hard_link_is_the_same_file() {
    let temp = TempDir::new();
    let source = temp.file("a.txt", "one");
    let link = create_link(LinkKind::HardLink, &picked(&source), &temp.dir("out")).unwrap();
    assert!(!fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_same_file(&link, &source);
    fs::remove_file(&source).unwrap();
    assert!(link.exists(), "a hard link outlives the first name");
}

#[test]
fn unicode_names_are_preserved() {
    let temp = TempDir::new();
    let name = "\u{8cc7}\u{6599} caf\u{e9} \u{1f517}.txt";
    let source = temp.file(name, "x");
    let out = temp.dir("\u{76ee}\u{6807}");
    let link = create_link(LinkKind::HardLink, &picked(&source), &out).unwrap();
    assert_eq!(link.file_name().unwrap(), name);
    assert_same_file(&link, &source);
}

#[test]
fn long_paths_work_for_hard_links_and_junctions() {
    let temp = TempDir::new();
    let mut deep = temp.0.clone();
    while deep.as_os_str().len() < 400 {
        deep.push("a-folder-with-a-fairly-long-name");
    }
    fs::create_dir_all(&deep).unwrap();
    let source = deep.join("file.txt");
    fs::write(&source, "x").unwrap();

    let link = create_link(LinkKind::HardLink, &picked(&source), &deep).unwrap();
    assert_eq!(link.file_name().unwrap(), "file (1).txt");
    assert_same_file(&link, &source);

    let junction = create_link(LinkKind::Junction, &picked(&deep), &temp.dir("out")).unwrap();
    assert_eq!(junction.canonicalize().unwrap(), deep.canonicalize().unwrap());
    let nested = create_link(LinkKind::Junction, &picked(&temp.dir("near")), &deep).unwrap();
    assert!(nested.is_dir());
}

#[test]
fn collisions_are_numbered_and_never_overwrite() {
    let temp = TempDir::new();
    let source = temp.file("a.txt", "source");
    let out = temp.dir("out");
    fs::write(out.join("a.txt"), "unrelated").unwrap();
    for expected in ["a (1).txt", "a (2).txt"] {
        let link = create_link(LinkKind::HardLink, &picked(&source), &out).unwrap();
        assert_eq!(link.file_name().unwrap(), expected);
    }
    assert_eq!(fs::read_to_string(out.join("a.txt")).unwrap(), "unrelated");

    let folder = temp.dir("v1.2");
    fs::create_dir(out.join("v1.2")).unwrap();
    let junction = create_link(LinkKind::Junction, &picked(&folder), &out).unwrap();
    assert_eq!(junction.file_name().unwrap(), "v1.2 (1)");
}

#[test]
fn junction_resolves_and_removing_it_keeps_the_target() {
    let temp = TempDir::new();
    let folder = temp.dir("data");
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    let junction = create_link(LinkKind::Junction, &picked(&folder), &temp.dir("out")).unwrap();
    assert_eq!(junction.canonicalize().unwrap(), folder.canonicalize().unwrap());
    assert_eq!(fs::read_link(&junction).unwrap(), folder.canonicalize().map(plain).unwrap());
    fs::remove_dir(&junction).unwrap();
    assert_eq!(fs::read_to_string(folder.join("keep.txt")).unwrap(), "keep");
}

/// Drops the `\\?\` prefix that `canonicalize` adds.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(text) => PathBuf::from(text),
        None => path,
    }
}

#[test]
fn batch_continues_after_a_deleted_source() {
    let temp = TempDir::new();
    let sources = ["1.txt", "2.txt", "3.txt"].map(|name| picked(&temp.file(name, name)));
    fs::remove_file(&sources[1].path).unwrap();
    let out = temp.dir("out");
    let Err(BatchLinkError::Failed { created, failures }) =
        execute_batch(LinkKind::HardLink, &out, &sources)
    else {
        panic!("the deleted source must be reported");
    };
    assert_eq!(created, [out.join("1.txt"), out.join("3.txt")]);
    assert_eq!(failures.len(), 1);
    assert!(matches!(&failures[0].error, LinkError::SourceMissing(path) if *path == sources[1].path));
    assert!(created.iter().all(|path| path.exists()));
}

#[test]
fn a_source_that_changed_kind_is_rejected() {
    let temp = TempDir::new();
    let source = picked(&temp.file("item", "x"));
    fs::remove_file(&source.path).unwrap();
    fs::create_dir(&source.path).unwrap();
    assert!(matches!(
        create_link(LinkKind::HardLink, &source, &temp.dir("out")),
        Err(LinkError::SourceKindChanged(_))
    ));
}

#[test]
fn symbolic_links_store_the_expected_target() {
    let temp = TempDir::new();
    let file = temp.file("a.txt", "file");
    let folder = temp.dir("folder");
    fs::write(folder.join("inner.txt"), "inner").unwrap();
    let out = temp.dir("out");

    let Some(link) = symlink(LinkKind::Symbolic, &file, &out) else {
        return;
    };
    assert_eq!(fs::read_link(&link).unwrap(), file);
    assert_eq!(fs::read_to_string(&link).unwrap(), "file");

    let link = symlink(LinkKind::RelativeSymbolic, &file, &out).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), Path::new(r"..\a.txt"));
    assert_eq!(fs::read_to_string(&link).unwrap(), "file");

    let link = symlink(LinkKind::RelativeSymbolic, &folder, &out).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), Path::new(r"..\folder"));
    assert_eq!(fs::read_to_string(link.join("inner.txt")).unwrap(), "inner");
}

fn link(kind: LinkKind, source: &Path, target: &Path) -> PathBuf {
    create_link(kind, &picked(source), target).unwrap()
}

/// Every name in a folder, to show that no temporary link is left behind.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn inspecting_a_hard_link_lists_every_name() {
    let temp = TempDir::new();
    let first = temp.file("\u{8cc7}.txt", "x");
    assert!(!is_link(&first));
    assert_eq!(inspect_link(&first).unwrap(), None);

    let second = link(LinkKind::HardLink, &first, &temp.dir("one"));
    let third = link(LinkKind::HardLink, &first, &temp.dir("two"));
    assert!(is_link(&first) && is_link(&third));
    let Some(ExistingLink::HardLink { mut names }) = inspect_link(&second).unwrap() else {
        panic!("expected a hard link");
    };
    let mut expected = [first, second, third].map(|path| plain(path.canonicalize().unwrap()));
    names.sort();
    expected.sort();
    assert_eq!(names, expected);
}

#[test]
fn inspecting_and_copying_a_junction_keeps_its_target() {
    let temp = TempDir::new();
    let folder = temp.dir("data");
    fs::write(folder.join("keep.txt"), "keep").unwrap();
    assert!(!is_link(&folder));
    let junction = link(LinkKind::Junction, &folder, &temp.dir("one"));
    assert!(is_link(&junction));

    let copy = copy_link(&junction, &temp.dir("two")).unwrap();
    let expected = ExistingLink::Junction {
        target: plain(folder.canonicalize().unwrap()),
    };
    for path in [&junction, &copy] {
        assert_eq!(inspect_link(path).unwrap().as_ref(), Some(&expected));
    }
    let numbered = copy_link(&junction, &temp.dir("two")).unwrap();
    assert_eq!(numbered.file_name().unwrap(), "data (1)");

    fs::remove_dir_all(&folder).unwrap();
    let dangling = copy_link(&junction, &temp.dir("three")).unwrap();
    assert_eq!(inspect_link(&dangling).unwrap(), Some(expected));
}

#[test]
fn copying_a_hard_link_adds_a_name_and_ordinary_items_are_refused() {
    let temp = TempDir::new();
    let file = temp.file("a.txt", "x");
    let out = temp.dir("out");
    assert!(matches!(copy_link(&file, &out), Err(LinkError::NotALink(_))));
    assert!(matches!(copy_link(&temp.dir("real"), &out), Err(LinkError::NotALink(_))));
    assert!(names(&out).is_empty());

    let second = link(LinkKind::HardLink, &file, &temp.dir("one"));
    let copy = copy_link(&second, &out).unwrap();
    assert_same_file(&copy, &file);
}

#[test]
fn replacing_a_junction_changes_only_the_link() {
    let temp = TempDir::new();
    let (old, new) = (temp.dir("old"), temp.dir("new"));
    fs::write(old.join("old.txt"), "old").unwrap();
    fs::write(new.join("new.txt"), "new").unwrap();
    let out = temp.dir("out");
    let junction = link(LinkKind::Junction, &old, &out);

    replace_link(&junction, &new).unwrap();
    assert_eq!(names(&junction), ["new.txt"]);
    assert_eq!(names(&old), ["old.txt"], "the old target keeps its content");
    assert_eq!(names(&out), ["old"], "no temporary link is left");

    assert!(matches!(replace_link(&junction, &new), Err(LinkError::AlreadyLinked(_))));
    fs::remove_dir_all(&new).unwrap();
    replace_link(&junction, &old).unwrap();
    assert_eq!(names(&junction), ["old.txt"], "a dangling link can be repaired");
}

#[test]
fn replacing_a_hard_link_keeps_the_old_content_under_its_other_name() {
    let temp = TempDir::new();
    let (old, new) = (temp.file("old.txt", "old"), temp.file("new.txt", "new"));
    let out = temp.dir("out");
    let name = link(LinkKind::HardLink, &old, &out);
    replace_link(&name, &new).unwrap();
    assert_eq!(fs::read_to_string(&old).unwrap(), "old");
    assert_eq!(fs::read_to_string(&name).unwrap(), "new");
    assert_same_file(&name, &new);
    assert_eq!(names(&out), ["old.txt"]);
}

#[test]
fn replacing_refuses_ordinary_items_and_mismatched_sources() {
    let temp = TempDir::new();
    let (file, folder) = (temp.file("a.txt", "only copy"), temp.dir("folder"));
    let other = temp.file("b.txt", "b");
    assert!(matches!(replace_link(&file, &other), Err(LinkError::NotALink(_))));
    assert_eq!(fs::read_to_string(&file).unwrap(), "only copy");
    assert!(matches!(replace_link(&folder, &temp.dir("x")), Err(LinkError::NotALink(_))));

    let junction = link(LinkKind::Junction, &folder, &temp.dir("out"));
    let before = inspect_link(&junction).unwrap();
    assert!(matches!(
        replace_link(&junction, &file),
        Err(LinkError::ReplacementKindMismatch(_))
    ));
    assert!(matches!(
        replace_link(&junction, &temp.0.join("missing")),
        Err(LinkError::SourceMissing(_))
    ));
    assert_eq!(inspect_link(&junction).unwrap(), before);
}

#[test]
fn a_failed_replacement_puts_the_original_back() {
    let temp = TempDir::new();
    let folder = temp.dir("data");
    let inner = temp.dir(r"data\inner");
    fs::write(inner.join("inner.txt"), "x").unwrap();
    let out = temp.dir("out");
    let first = link(LinkKind::Junction, &folder, &out);
    let second = link(LinkKind::Junction, &temp.dir("other"), &out);
    let before = inspect_link(&second).unwrap();

    // Another program holding the link open without sharing makes the rename
    // fail after the new link has already been created.
    use std::os::windows::fs::OpenOptionsExt;
    const BACKUP_SEMANTICS_AND_OPEN_REPARSE_POINT: u32 = 0x0220_0000;
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(BACKUP_SEMANTICS_AND_OPEN_REPARSE_POINT)
        .open(&second)
        .unwrap();
    assert!(replace_link(&second, &folder).is_err());
    drop(lock);
    assert_eq!(inspect_link(&second).unwrap(), before);
    assert_eq!(names(&out), ["data", "other"]);

    // The source is reached through the link itself. A junction stores the real
    // folder, so this has to work and must not become a loop.
    replace_link(&first, &first.join("inner")).unwrap();
    assert_eq!(names(&first), ["inner.txt"]);
}

#[test]
fn symbolic_links_are_inspected_copied_and_replaced() {
    let temp = TempDir::new();
    let (file, other) = (temp.file("a.txt", "a"), temp.file("b.txt", "b"));
    let folder = temp.dir("folder");
    let (one, deep) = (temp.dir("one"), temp.dir(r"two\three"));

    let Some(absolute) = symlink(LinkKind::Symbolic, &file, &one) else {
        return;
    };
    let relative = symlink(LinkKind::RelativeSymbolic, &file, &one).unwrap();
    let directory = symlink(LinkKind::Symbolic, &folder, &one).unwrap();
    let describe = |path: &Path| match inspect_link(path).unwrap() {
        Some(ExistingLink::Symbolic {
            target,
            relative,
            is_dir,
        }) => (target, relative, is_dir),
        found => panic!("expected a symbolic link, found {found:?}"),
    };
    assert_eq!(describe(&absolute), (file.clone(), false, false));
    assert_eq!(describe(&relative), (r"..\a.txt".into(), true, false));
    assert_eq!(describe(&directory), (folder.clone(), false, true));

    let copy = copy_link(&relative, &deep).unwrap();
    assert_eq!(describe(&copy), (r"..\..\a.txt".into(), true, false));
    assert_eq!(fs::read_to_string(&copy).unwrap(), "a");
    let copy = copy_link(&directory, &deep).unwrap();
    assert_eq!(describe(&copy), (folder, false, true));

    replace_link(&relative, &other).unwrap();
    assert_eq!(describe(&relative), (r"..\b.txt".into(), true, false));
    assert_eq!(fs::read_to_string(&relative).unwrap(), "b");
    assert_eq!(fs::read_to_string(&file).unwrap(), "a");

    // Reached through the link itself: this would end in a loop, so the
    // original has to come back.
    let nested = temp.dir(r"folder\nested");
    let before = describe(&directory);
    assert!(replace_link(&directory, &directory.join("nested")).is_err());
    assert_eq!(describe(&directory), before);
    assert!(nested.is_dir());
    assert_eq!(names(&one).len(), 3, "no temporary link is left");
}
