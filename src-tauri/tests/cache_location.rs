#![cfg(windows)]

use std::path::Path;
use std::process::Command;

#[test]
fn installed_and_portable_copies_resolve_distinct_data_directories() {
    // Use child environments only. The rest of the test suite has its own cache.
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let local = root.join("Local");
    let install = root.join("Program Files/Pulseboard");
    let portable = root.join("Program Files Copy/Pulseboard");
    for dir in [&install, &portable] {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::copy(env!("CARGO_BIN_EXE_pulseboard-cli"), dir.join("cli.exe")).unwrap();
    }

    let save = |dir: &Path, cache: Option<&Path>| {
        let mut cli = Command::new(dir.join("cli.exe"));
        cli.current_dir(root)
            .env_remove("PULSEBOARD_CACHE")
            .env("ProgramFiles", root.join("PROGRAM FILES"))
            .env_remove("ProgramW6432")
            .env_remove("ProgramFiles(x86)")
            .env("LOCALAPPDATA", &local);
        if let Some(cache) = cache {
            cli.env("PULSEBOARD_CACHE", cache);
        }
        let result = cli.args(["roots", "add", "."]).output().unwrap();
        assert!(result.status.success(), "{result:?}");
    };

    save(&install, None);
    assert!(local.join("Pulseboard/cache/config.json").is_file());
    assert!(!install.join("cache").exists());
    save(&portable, None);
    assert!(portable.join("cache/config.json").is_file());
    save(&install, Some(Path::new("override")));
    assert!(root.join("override/config.json").is_file());
}
