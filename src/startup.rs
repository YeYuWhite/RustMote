//! Preview-only startup log. Do not register or alter legacy startup tasks or shortcuts.
use std::{io::Write, time::SystemTime};
pub fn log(event: &str) {
    let path = crate::config::path().with_file_name("startup.log");
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let reset = path.metadata().is_ok_and(|m| m.len() > 65536);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(reset)
        .append(!reset)
        .open(path)
    {
        let t = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(f, "{t} pid={} {event}", std::process::id());
    }
}
