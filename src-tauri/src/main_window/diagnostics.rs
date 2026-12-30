//! A bounded, best-effort log of window events only. Never enqueue player
//! information, page content, cursor positions, or a record for every move.
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

const LIMIT: u64 = 256 * 1024;
struct Journal(SyncSender<String>);

pub(crate) fn start(app: &AppHandle) {
    let Ok(directory) = app.path().app_log_dir() else {
        return;
    };
    let (sender, receiver) = mpsc::sync_channel(128);
    if std::thread::Builder::new()
        .name("leaguekit-window-log".into())
        .spawn(move || {
            if let Err(err) = write_log(&directory, receiver, LIMIT) {
                tracing::warn!(%err, "Window logging unavailable");
            }
        })
        .is_ok()
    {
        app.manage(Journal(sender));
    }
}

pub(super) fn record(app: &AppHandle, message: std::fmt::Arguments<'_>) {
    if let Some(log) = app.try_state::<Journal>() {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let _ = log.0.try_send(format!("{time} {message}"));
    }
}

fn write_log(directory: &Path, rx: Receiver<String>, limit: u64) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let path = directory.join("window.log");
    let mut file = OpenOptions::new().create(true).append(true).open(&path)?;
    let mut size = file.metadata()?.len();
    let mut header = true;
    for event in rx {
        if size >= limit {
            // Windows append-only handles cannot truncate the open file.
            file = fs::File::create(&path)?;
            size = 0;
            header = true;
        }
        if header {
            let line = format!(
                "LeagueKit {} window-v2 build={}",
                env!("CARGO_PKG_VERSION"),
                option_env!("LEAGUEKIT_BUILD_ID").unwrap_or("local")
            );
            writeln!(file, "{line}")?;
            size += line.len() as u64 + 1;
            header = false;
        }
        writeln!(file, "{event}")?;
        size += event.len() as u64 + 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_trace_is_bounded_and_includes_the_build_and_last_action() {
        let directory =
            std::env::temp_dir().join(format!("leaguekit-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("window.log");
        std::fs::write(&path, b"previous session").unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(2);
        sender.send("close ticket=43".to_owned()).unwrap();
        drop(sender);
        write_log(&directory, receiver, 10).unwrap();
        let contents = std::fs::read_to_string(&path).unwrap();
        assert!(contents.contains("window-v2"));
        assert!(contents.contains("close ticket=43"));
        assert!(!contents.contains("previous session"));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
