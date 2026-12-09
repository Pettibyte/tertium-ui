//! Match local paths and format decoded destinations for any host.

/// A destination from the generated route table and its decoded parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pattern: &'static str,
    segments: Vec<String>,
}

impl Route {
    /// Construct a destination from parameters in pattern order. Generated destinations call this.
    pub fn new(pattern: &'static str, segments: impl IntoIterator<Item = String>) -> Self {
        Self {
            pattern,
            segments: segments.into_iter().collect(),
        }
    }

    /// The page pattern, with parameters spelled `[name]`.
    pub fn pattern(&self) -> &'static str {
        self.pattern
    }

    /// Decoded parameter values in pattern order, with no literal segments.
    pub fn segments(&self) -> &[String] {
        &self.segments
    }

    /// Check that a decoded value can survive as one URL segment.
    pub fn valid_segment(value: &str) -> bool {
        !matches!(value, "" | "." | "..") && !value.chars().any(char::is_control)
    }

    /// Format a local path, or return `None` if a parameter or pattern is invalid.
    pub fn path(&self) -> Option<String> {
        use std::fmt::Write;
        let mut path = String::new();
        let mut args = self.segments.iter();
        for part in split_path(self.pattern)? {
            path.push('/');
            if parameter(part) {
                let value = args.next()?;
                if !Self::valid_segment(value) {
                    return None;
                }
                for byte in value.bytes() {
                    if unreserved(byte) {
                        path.push(char::from(byte));
                    } else {
                        write!(path, "%{byte:02X}").expect("writing to String cannot fail");
                    }
                }
            } else if Self::valid_segment(part) && part.bytes().all(unreserved) {
                path.push_str(part);
            } else {
                return None;
            }
        }
        if path.is_empty() {
            path.push('/');
        }
        args.next().is_none().then_some(path)
    }
}

/// The generated list of local route patterns.
pub struct RouteTable(&'static [&'static str]);

impl RouteTable {
    /// Build a matcher from the checked page patterns.
    pub const fn new(patterns: &'static [&'static str]) -> Self {
        Self(patterns)
    }

    /// Match a local path. Query and fragment text never supplies parameters.
    pub fn match_path(&self, path: &str) -> Option<Route> {
        match_path(self.0.iter().copied(), path)
    }
}

pub(super) fn match_path(
    patterns: impl IntoIterator<Item = &'static str>,
    path: &str,
) -> Option<Route> {
    let path = path.split(['?', '#']).next()?;
    // Split before decoding so an encoded slash stays inside its parameter.
    let segments: Vec<_> = split_path(path)?.map(decode).collect::<Option<_>>()?;
    patterns
        .into_iter()
        .filter_map(|pattern| {
            let parts: Vec<_> = split_path(pattern)?.collect();
            if parts.len() != segments.len() {
                return None;
            }
            let mut args = Vec::new();
            let mut specificity = Vec::new();
            for (part, value) in parts.into_iter().zip(&segments) {
                let param = parameter(part);
                if param {
                    args.push(value.clone());
                } else if part != value {
                    return None;
                }
                // Compare left to right, not by the total number of literals.
                specificity.push(!param);
            }
            Some((specificity, Route::new(pattern, args)))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, route)| route)
}

fn split_path(path: &str) -> Option<impl Iterator<Item = &str>> {
    let rest = path.strip_prefix('/')?;
    Some(
        rest.split('/')
            .take(if rest.is_empty() { 0 } else { usize::MAX }),
    )
}

fn parameter(part: &str) -> bool {
    part.starts_with('[') && part.ends_with(']') && part.len() > 2
}

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~".contains(&byte)
}

fn decode(segment: &str) -> Option<String> {
    let mut raw = segment.bytes();
    let mut decoded = Vec::with_capacity(segment.len());
    while let Some(byte) = raw.next() {
        decoded.push(if byte == b'%' {
            let high = (raw.next()? as char).to_digit(16)?;
            let low = (raw.next()? as char).to_digit(16)?;
            (16 * high + low) as u8
        } else {
            byte
        });
    }
    let value = String::from_utf8(decoded).ok()?;
    Route::valid_segment(&value).then_some(value)
}
