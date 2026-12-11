//! Updates from the GitHub releases. Once a day it looks for a newer release and the tray menu
//! offers it; installing downloads it, puts it in place of this copy and starts the new one.
//!
//! Only in the builds of the release workflow (`YESYESYES_RELEASE` set at build time): a copy
//! built from source is updated with `git pull`. Downloads go through the system's `curl` and
//! `tar`/`ditto` (macOS, Windows 10 and later, most Linux), so the binary carries no TLS.

use crate::state::State;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

const REPO: &str = "jacopoRufini/yesyesyes";
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const TICK: Duration = Duration::from_secs(60 * 60);
/// Given to the new copy: it waits for this one to quit (tray icon, port) before starting.
pub const AFTER_UPDATE: &str = "--after-update";

/// The release file for this system, as the release workflow names it.
fn asset() -> Option<&'static str> {
    if option_env!("YESYESYES_RELEASE").is_none() {
        None
    } else if cfg!(target_os = "macos") {
        Some("yesyesyes-macos-universal.zip")
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some("yesyesyes-windows-x86_64.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("yesyesyes-linux-x86_64.tar.gz")
    } else {
        None
    }
}

/// Whether this build updates itself (a release build, on a system with a release file).
pub fn available() -> bool {
    asset().is_some()
}

/// Checks at start, then once a day while "Check for updates" is on.
pub fn start(state: State, ctx: egui::Context) {
    if asset().is_none() {
        return;
    }
    std::thread::spawn(move || {
        let mut last: Option<SystemTime> = None;
        loop {
            let due = last.is_none_or(|t| t.elapsed().map_or(true, |e| e >= EVERY));
            if due && state.lock().config.check_updates {
                last = Some(SystemTime::now());
                match latest() {
                    Ok(version) if newer(&version, env!("CARGO_PKG_VERSION")) => {
                        state.lock().update = Some(version);
                        ctx.request_repaint();
                    }
                    Ok(_) => {}
                    Err(e) => eprintln!("yesyesyes: cannot check for updates: {e}"),
                }
            }
            std::thread::sleep(TICK);
        }
    });
}

/// From the tray: installs the release found, then quits for the new copy. On failure the window
/// opens with the reason.
pub fn install(state: State, ctx: egui::Context) {
    let version = {
        let mut shared = state.lock();
        if shared.updating {
            return;
        }
        let Some(version) = shared.update.clone() else { return };
        shared.updating = true;
        version
    };
    ctx.request_repaint();
    std::thread::spawn(move || {
        match install_version(&version) {
            Ok(()) => {
                crate::llm_bridge::release(&state);
                std::process::exit(0);
            }
            Err(e) => {
                let mut shared = state.lock();
                shared.updating = false;
                shared.error = Some(format!("Could not update to {version}: {e}"));
                shared.show_window = true;
            }
        }
        ctx.request_repaint();
    });
}

/// At start: waits for the copy that updated to quit, and removes what it left (Windows).
pub fn after_start() {
    if std::env::args().any(|a| a == AFTER_UPDATE) {
        std::thread::sleep(Duration::from_secs(2));
    }
    if cfg!(windows)
        && let Ok(target) = target()
    {
        let _ = std::fs::remove_file(old_exe(&target));
    }
}

/// The version of the latest release, without the `v` of its tag.
fn latest() -> Result<String, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = run(command("curl").args(["-fsSL", "--max-time", "30", "-H", "Accept: application/vnd.github+json", &url]))?;
    let json: serde_json::Value = serde_json::from_slice(&body).map_err(|e| format!("unexpected answer from GitHub: {e}"))?;
    let tag = json["tag_name"].as_str().ok_or("no tag in GitHub's answer")?;
    Ok(tag.trim_start_matches('v').to_string())
}

/// Compares `1.10.0` and `1.9.2` number by number.
fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parse(candidate) > parse(current)
}

/// What an update replaces: the `.app` bundle on macOS, the executable elsewhere.
fn target() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the yesyesyes executable: {e}"))?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if cfg!(target_os = "macos") {
        // …/yesyesyes.app/Contents/MacOS/yesyesyes
        exe.ancestors()
            .nth(3)
            .filter(|p| p.extension().is_some_and(|e| e == "app"))
            .map(Path::to_path_buf)
            .ok_or_else(|| "yesyesyes is not running from its .app: download the new version by hand".into())
    } else {
        Ok(exe)
    }
}

/// Windows cannot replace a running executable, only rename it: the old one waits here.
fn old_exe(target: &Path) -> PathBuf {
    target.with_extension("exe.old")
}

fn install_version(version: &str) -> Result<(), String> {
    let asset = asset().ok_or("no release build for this system")?;
    let target = target()?;
    let dir = target.parent().ok_or("cannot find the folder of yesyesyes")?;
    // Unpacked next to the target, so putting it in place is a rename on the same disk.
    let work = dir.join(".yesyesyes-update");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot write to {}: {e}", dir.display()))?;
    let result = download_and_swap(version, asset, &target, &work);
    let _ = std::fs::remove_dir_all(&work);
    result?;
    relaunch(&target)
}

fn download_and_swap(version: &str, asset: &str, target: &Path, work: &Path) -> Result<(), String> {
    let archive = work.join(asset);
    let url = format!("https://github.com/{REPO}/releases/download/v{version}/{asset}");
    run(command("curl").args(["-fsSL", "--max-time", "600", "-o"]).arg(&archive).arg(&url))?;
    let new = if cfg!(target_os = "macos") {
        run(command("ditto").args(["-x", "-k"]).arg(&archive).arg(work))?;
        work.join("yesyesyes.app")
    } else {
        run(command("tar").arg("-xf").arg(&archive).arg("-C").arg(work))?;
        work.join(if cfg!(windows) { "yesyesyes.exe" } else { "yesyesyes" })
    };
    if !new.exists() {
        return Err(format!("{asset} does not hold {}", new.file_name().unwrap_or_default().to_string_lossy()));
    }
    // Linux replaces the file in one rename; the running copy keeps the old one open.
    // macOS and Windows move the old one aside first, and back if the new one cannot go in.
    let aside = if cfg!(target_os = "macos") {
        Some(work.join("old.app"))
    } else if cfg!(windows) {
        let old = old_exe(target);
        let _ = std::fs::remove_file(&old);
        Some(old)
    } else {
        None
    };
    if let Some(aside) = &aside {
        std::fs::rename(target, aside).map_err(|e| format!("cannot move {}: {e}", target.display()))?;
    }
    if let Err(e) = std::fs::rename(&new, target) {
        if let Some(aside) = &aside {
            let _ = std::fs::rename(aside, target);
        }
        return Err(format!("cannot write {}: {e}", target.display()));
    }
    Ok(())
}

fn relaunch(target: &Path) -> Result<(), String> {
    let mut start = if cfg!(target_os = "macos") {
        // -n: a new instance, while this one is still running.
        let mut open = command("open");
        open.arg("-n").arg(target).args(["--args", AFTER_UPDATE]);
        open
    } else {
        let mut exe = command(&target.to_string_lossy());
        exe.arg(AFTER_UPDATE);
        exe
    };
    start.spawn().map(drop).map_err(|e| format!("updated, but cannot start it again ({e}): start yesyesyes by hand"))
}

fn command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashing for curl and tar.
        command.creation_flags(0x0800_0000);
    }
    command
}

fn run(command: &mut Command) -> Result<Vec<u8>, String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let output = command.output().map_err(|e| format!("cannot run {program}: {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!("{program} failed: {}", String::from_utf8_lossy(&output.stderr).trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("1.10.0", "1.9.2"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("0.9.0", "1.0.0"));
    }

    #[test]
    fn keeps_the_old_windows_exe_next_to_the_new_one() {
        assert_eq!(old_exe(Path::new("C:/apps/yesyesyes.exe")), PathBuf::from("C:/apps/yesyesyes.exe.old"));
    }
}
