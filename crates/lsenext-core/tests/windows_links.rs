//! Creates real links in a temporary directory and reads them back.
#![cfg(windows)]

use lsenext_core::{
    create_link, execute_batch, source_is_dir, BatchLinkError, LinkError, LinkKind, PickedSource,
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
