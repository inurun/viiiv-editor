use std::io;
use std::process::Command;

#[cfg(target_os = "macos")]
const OPENER: &[&str] = &["/usr/bin/open"];
/// Unlike `start`, it takes the URL as it is, without a shell.
#[cfg(windows)]
const OPENER: &[&str] = &["rundll32.exe", "url.dll,FileProtocolHandler"];
#[cfg(not(any(target_os = "macos", windows)))]
const OPENER: &[&str] = &["xdg-open"];

/// Opens a web page in the browser that the person has chosen.
pub(crate) fn open(url: &str) -> io::Result<()> {
    let mut child = Command::new(OPENER[0])
        .args(&OPENER[1..])
        .arg(url)
        .spawn()?;
    // Some openers run as long as the browser does.
    std::thread::spawn(move || child.wait());
    Ok(())
}
