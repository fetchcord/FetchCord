//! Running the fastfetch binary: missing, and hung.

use std::time::Duration;

use probe::fastfetch::{run, RunError};
use probe::Probe;

#[test]
fn missing_binary_is_reported_and_native_takes_over() {
    assert!(matches!(run("fastfetch-does-not-exist", Duration::from_secs(1)), Err(RunError::NotInstalled)));

    let probe = Probe { fastfetch: Some("fastfetch-does-not-exist".into()), ..Probe::default() };
    let snapshot = probe.snapshot();
    assert_eq!(snapshot.fastfetch_error.as_deref(), Some("fastfetch is not installed"));
    assert!(snapshot.get(probe::Field::Os).is_some(), "native provider should still report the OS");
}

#[cfg(unix)]
#[test]
fn hung_binary_is_killed_at_the_deadline() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    let script = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("hung-fastfetch.sh");
    std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Another test spawning a process at the same moment can briefly hold
    // the freshly written script open, which makes exec fail with "text file
    // busy". That is an artefact of writing the script here, so retry it.
    let mut started = Instant::now();
    let mut result = run(script.to_str().unwrap(), Duration::from_millis(200));
    for _ in 0..20 {
        if !matches!(&result, Err(RunError::Io(e)) if e.raw_os_error() == Some(26)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        started = Instant::now();
        result = run(script.to_str().unwrap(), Duration::from_millis(200));
    }
    assert!(matches!(result, Err(RunError::TimedOut)), "{result:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}
