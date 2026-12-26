mod support;

use droidnest_runtime::{RuntimeServiceState, StorageError};
use support::TempDir;

#[test]
fn storage_reads_writes_and_deletes_relative_files() {
    let directory = TempDir::new();
    let services = RuntimeServiceState::new(Some(directory.join("app-data")));

    assert_eq!(services.read_storage("notes/state.txt").unwrap(), None);
    services
        .write_storage("notes/state.txt", Some("hello"))
        .expect("write storage file");
    assert_eq!(
        services.read_storage("notes/state.txt").unwrap(),
        Some("hello".to_string())
    );
    services
        .delete_storage("notes/state.txt")
        .expect("delete storage file");
    assert_eq!(services.read_storage("notes/state.txt").unwrap(), None);
}

#[test]
fn storage_rejects_absolute_and_parent_paths() {
    let directory = TempDir::new();
    let services = RuntimeServiceState::new(Some(directory.join("app-data")));

    for path in [
        "../outside.txt",
        "/outside.txt",
        "notes/../../outside.txt",
        "",
    ] {
        let error = services
            .write_storage(path, Some("blocked"))
            .expect_err("path should be rejected");
        assert!(matches!(
            error,
            StorageError::PathTraversal | StorageError::InvalidRequest
        ));
    }
}

#[test]
fn storage_requires_an_explicit_root() {
    let services = RuntimeServiceState::new(None);

    assert_eq!(
        services.read_storage("state.txt"),
        Err(StorageError::Unavailable)
    );
    assert_eq!(
        services.write_storage("state.txt", Some("hello")),
        Err(StorageError::Unavailable)
    );
}
