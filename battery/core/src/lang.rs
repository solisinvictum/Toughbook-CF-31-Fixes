//! German or English, depending on the system language.

use crate::Date;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lang {
    De,
    En,
}

impl Lang {
    pub fn detect() -> Self {
        Self::from_locales(["LC_ALL", "LC_MESSAGES", "LANG"].map(|v| std::env::var(v).ok()))
    }

    /// The first variable that is set decides.
    fn from_locales(values: [Option<String>; 3]) -> Self {
        match values.into_iter().flatten().find(|v| !v.is_empty()) {
            Some(v) if v == "de" || v.starts_with("de_") => Self::De,
            _ => Self::En,
        }
    }

    pub fn t<'a>(self, de: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::De => de,
            Self::En => en,
        }
    }

    pub fn number(self, value: f64, decimals: usize) -> String {
        let text = format!("{value:.decimals$}");
        match self {
            Self::De => text.replace('.', ","),
            Self::En => text,
        }
    }

    pub fn date(self, date: Date) -> String {
        match self {
            Self::De => format!("{:02}.{:02}.{}", date.day, date.month, date.year),
            Self::En => date.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_set_variable_decides() {
        let from = |a: &str, b: &str, c: &str| {
            Lang::from_locales([a, b, c].map(|v| (!v.is_empty()).then(|| v.to_string())))
        };
        assert_eq!(from("", "", "de_DE.UTF-8"), Lang::De);
        assert_eq!(from("C", "", "de_DE.UTF-8"), Lang::En);
        assert_eq!(from("", "de_AT.UTF-8", "en_US.UTF-8"), Lang::De);
        assert_eq!(from("", "", ""), Lang::En);
        assert_eq!(Lang::De.number(1.25, 1), "1,2");
    }
}
