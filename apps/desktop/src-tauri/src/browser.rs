use std::ffi::OsStr;
use std::io;
use std::process::Command;

#[cfg(target_os = "macos")]
const OPENER: &[&str] = &["/usr/bin/open"];
/// Unlike `start`, it takes the URL as it is, without a shell.
#[cfg(windows)]
const OPENER: &[&str] = &["rundll32.exe", "url.dll,FileProtocolHandler"];
#[cfg(not(any(target_os = "macos", windows)))]
const OPENER: &[&str] = &["xdg-open"];

/// Opens a web page or a folder with what the person has chosen for it.
pub(crate) fn open(target: impl AsRef<OsStr>) -> io::Result<()> {
    let mut child = Command::new(OPENER[0])
        .args(&OPENER[1..])
        .arg(target)
        .spawn()?;
    // Some openers run as long as what they open.
    std::thread::spawn(move || child.wait());
    Ok(())
}
