//! What the helper and the plugin that runs it have to agree on.

use serde::{Deserialize, Serialize};

/// The menu of the app assigns no others.
pub const MAX_CHARACTERS: usize = 10;

/// A character of the app, as `list` prints it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub styles: Vec<String>,
}

macro_rules! failures {
    ($($(#[$doc:meta])* $name:ident = $code:literal, $reason:literal;)*) => {
        /// Why the helper has done nothing. Its exit status tells which, since the Host passes on nothing else of a failed program.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Failure { $($(#[$doc])* $name = $code,)* }

        impl Failure {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            /// For a person who runs the helper in a terminal.
            pub fn reason(self) -> &'static str {
                match self { $(Self::$name => $reason,)* }
            }
        }
    };
}

failures! {
    Usage = 2, "usage: viiiv-aivoice2 probe | list | speak --text=… --character=… [--position=…] [--volume=…] [--speed=…] [--pitch=…] [--range=…] [--styles={…}] --out <file>";
    Unsupported = 10, "this system is not supported, only macOS is";
    NotRunning = 11, "A.I.VOICE2 is not running";
    NotTrusted = 12, "the app that runs this may not use Accessibility (System Settings > Privacy & Security)";
    Locked = 13, "the screen is locked";
    /// On another space, hidden or minimized.
    OutOfSight = 14, "the window of A.I.VOICE2 is not on the current desktop";
    Unsaved = 15, "the project in A.I.VOICE2 has unsaved changes";
    Busy = 16, "A.I.VOICE2 shows another screen or dialog";
    NoCharacter = 17, "A.I.VOICE2 does not have this character among its first 10";
    /// Its dialog for a folder cannot be used from the background.
    NamingRule = 18, "A.I.VOICE2 has to name files by its naming rule";
    /// It is not the version or the language that this was made for.
    UnknownScreen = 19, "the screen of A.I.VOICE2 is not as expected";
    NotTyped = 20, "A.I.VOICE2 did not take the text";
    NoStyle = 21, "the character does not have this style";
    NoSound = 22, "A.I.VOICE2 made no WAV with 16 bits";
    TimedOut = 23, "A.I.VOICE2 took too long";
    File = 24, "the file cannot be written";
    OtherProject = 25, "another project was opened in A.I.VOICE2 meanwhile";
    SeveralSounds = 26, "A.I.VOICE2 split the line into several files";
}

impl Failure {
    pub fn code(self) -> u8 {
        self as u8
    }

    /// `status` is how the system names the end of a program, such as `exit status: 13`.
    pub fn of_status(status: &str) -> Option<Self> {
        // What Unix and what Windows says.
        let starts = ["exit status: ", "exit code: "].iter();
        let mut codes = starts.filter_map(|start| status.strip_prefix(start));
        let code = codes.next()?.parse().ok()?;
        let mut all = Self::ALL.iter().copied();
        all.find(|it| it.code() == code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_known_by_its_exit_status() {
        for failure in Failure::ALL {
            let code = failure.code();
            for status in [format!("exit status: {code}"), format!("exit code: {code}")] {
                assert_eq!(Failure::of_status(&status), Some(*failure));
            }
        }
        for other in [
            "signal: 11",
            "signal: 9 (SIGKILL)",
            "exit status: 1",
            "timed out",
            "",
        ] {
            assert_eq!(Failure::of_status(other), None, "{other}");
        }
    }
}
