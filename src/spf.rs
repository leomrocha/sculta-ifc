use crate::SCHEMA;
use std::fmt::{self, Write};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Id(usize);

impl fmt::Display for Id {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "#{}", self.0)
    }
}

/// Part 21 DATA writer. Entity types and tokens come from internal encoders.
pub(crate) struct Writer {
    data: String,
    next: usize,
}

impl Writer {
    pub(crate) fn whole_model(filename: &str) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|s| utc_timestamp(s.as_secs()))
            .unwrap_or_default();
        Self {
            data: format!(
                "ISO-10303-21;\nHEADER;\n\
                 FILE_DESCRIPTION(('Sculta IFC scene export'),'2;1');\n\
                 FILE_NAME({},{},(''),(''),'sculta-ifc','sculta-ifc','');\n\
                 FILE_SCHEMA(('{SCHEMA}'));\nENDSEC;\nDATA;\n",
                Quoted(filename),
                Quoted(&timestamp),
            ),
            next: 1,
        }
    }

    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::whole_model("fixture.ifc")
    }

    pub(crate) fn entity(&mut self, kind: &str, args: impl fmt::Display) -> Id {
        let id = self.reserve();
        self.entity_at(id, kind, args);
        id
    }

    pub(crate) fn reserve(&mut self) -> Id {
        let id = Id(self.next);
        self.next += 1;
        id
    }

    pub(crate) fn entity_at(&mut self, id: Id, kind: &str, args: impl fmt::Display) {
        let _ = writeln!(self.data, "{id}={kind}({args});");
    }

    pub(crate) fn finish(mut self) -> String {
        self.data.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
        self.data
    }
}

fn utc_timestamp(s: u64) -> String {
    let days = (s / 86_400) as i64;
    let time = s % 86_400;
    // Gregorian conversion in 400-year cycles, with March as month zero.
    let offset = days + 719_468;
    let era = offset.div_euclid(146_097);
    let doe = offset.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month_index = (5 * doy + 2) / 153;
    let day = doy - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = era * 400 + yoe + i64::from(month < 3);
    let hour = time / 3_600;
    let minute = (time / 60) % 60;
    let second = time % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

pub(crate) struct Quoted<'a>(pub(crate) &'a str);

impl fmt::Display for Quoted<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_char('\'')?;
        for c in self.0.chars() {
            match c {
                '\'' => out.write_str("''")?,
                '\\' => out.write_str("\\\\")?,
                ' '..='~' => out.write_char(c)?,
                // ISO 10303-21:2016 6.4.3.4 uses the short directive for
                // U+0000 through U+001F and U+007F.
                c if c.is_ascii_control() => write!(out, "\\X\\{:02X}", u32::from(c))?,
                c if u32::from(c) <= 0xffff => write!(out, "\\X2\\{:04X}\\X0\\", u32::from(c))?,
                c => write!(out, "\\X4\\{:08X}\\X0\\", u32::from(c))?,
            }
        }
        out.write_char('\'')
    }
}

/// Real, never an INTEGER token. The geometry stage already rejected non-finite values.
pub(crate) struct Real(pub(crate) f64);

impl fmt::Display for Real {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 == 0.0 {
            return out.write_str("0.0");
        }
        let text = self.0.to_string();
        out.write_str(&text)?;
        if !text.contains('.') {
            out.write_str(".0")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Quoted, Real};

    #[test]
    fn part21_escapes_literals() {
        assert_eq!(
            Quoted("L'été\\😀").to_string(),
            concat!(
                r"'L''\X2\00E9\X0\t\X2\00E9\X0\",
                r"\\",
                r"\X4\0001F600\X0\'"
            )
        );
        assert_eq!(Quoted("a\n\t\u{7f}b").to_string(), r"'a\X\0A\X\09\X\7Fb'");
        assert_eq!(Real(-0.0).to_string(), "0.0");
        assert_eq!(Real(200.0).to_string(), "200.0");
    }
}
