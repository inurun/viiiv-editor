use std::collections::VecDeque;

/// What is wrong with the arguments.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Misuse(pub(crate) String);

pub(crate) type Result<T> = std::result::Result<T, Misuse>;

pub(crate) struct Spec {
    pub(crate) name: &'static str,
    pub(crate) arguments: &'static str,
    /// With `=` at the end if it takes a value.
    pub(crate) options: &'static [&'static str],
    pub(crate) about: &'static str,
}

pub(crate) struct Args {
    values: VecDeque<String>,
    options: Vec<(&'static str, String)>,
}

impl Args {
    /// `known` are the options that may be there.
    pub(crate) fn parse(
        args: impl IntoIterator<Item = String>,
        known: &[&'static str],
    ) -> Result<Self> {
        let mut args = args.into_iter();
        let mut parsed = Self {
            values: VecDeque::new(),
            options: Vec::new(),
        };
        while let Some(arg) = args.next() {
            if arg == "--" {
                parsed.values.extend(args);
                break;
            }
            if !arg.starts_with("--") {
                parsed.values.push_back(arg);
                continue;
            }
            let (name, given) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (&*arg, None),
            };
            let is_it = |option: &&&str| option.trim_end_matches('=') == name;
            let Some(option) = known.iter().find(is_it) else {
                return Err(Misuse(format!("unknown option {name}")));
            };
            let value = match (option.ends_with('='), given) {
                (true, Some(value)) => value,
                (true, None) => args
                    .next()
                    .ok_or_else(|| Misuse(format!("{name} needs a value")))?,
                (false, None) => String::new(),
                (false, Some(_)) => return Err(Misuse(format!("{name} takes no value"))),
            };
            parsed.options.push((option.trim_end_matches('='), value));
        }
        Ok(parsed)
    }

    pub(crate) fn has(&self, option: &str) -> bool {
        self.options.iter().any(|(name, _)| *name == option)
    }

    /// The last one counts.
    pub(crate) fn option(&self, option: &str) -> Option<&str> {
        self.all(option).last()
    }

    pub(crate) fn all(&self, option: &str) -> impl Iterator<Item = &str> {
        let options = self.options.iter();
        options.filter_map(move |(name, value)| (*name == option).then_some(value.as_str()))
    }

    pub(crate) fn next(&mut self, what: &str) -> Result<String> {
        let missing = || Misuse(format!("{what} is missing"));
        self.values.pop_front().ok_or_else(missing)
    }

    pub(crate) fn next_if_any(&mut self) -> Option<String> {
        self.values.pop_front()
    }

    /// At least one.
    pub(crate) fn rest(&mut self, what: &str) -> Result<Vec<String>> {
        let first = self.next(what)?;
        Ok(std::iter::once(first)
            .chain(self.values.drain(..))
            .collect())
    }

    pub(crate) fn end(&self) -> Result<()> {
        match self.values.front() {
            Some(value) => Err(Misuse(format!("{value:?} is too much"))),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Result<Args> {
        Args::parse(args.split(' ').map(str::to_owned), &["--json", "--row="])
    }

    #[test]
    fn options_come_anywhere_and_values_stay_in_order() {
        let mut args = parse("a --row 1 b --json --row=2 -- --row").unwrap();
        assert!(args.has("--json"));
        assert_eq!(args.all("--row").collect::<Vec<_>>(), ["1", "2"]);
        assert_eq!(args.option("--row"), Some("2"));
        assert_eq!(args.next("x").unwrap(), "a");
        assert!(args.end().is_err());
        assert_eq!(args.rest("x").unwrap(), ["b", "--row"]);
        assert!(args.end().is_ok());
        assert_eq!(args.next("x"), Err(Misuse("x is missing".to_owned())));
        for wrong in ["--other", "--row", "--json=1"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
