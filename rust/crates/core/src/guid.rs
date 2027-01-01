//! Shared GUID parsing, strongly typed domain GUID newtypes, and display-only
//! localized text wrapper.

use std::fmt;

use serde::{Deserialize, Serialize};

pub use orpheus_runtime::format::{parse_guid, trim_python_whitespace};

macro_rules! define_guid_newtype {
    ($name:ident, $doc:expr) => {
        #[doc = $doc]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            Eq,
            PartialEq,
            Ord,
            PartialOrd,
            Hash,
            Serialize,
            Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            pub const fn new(raw: u64) -> Self {
                Self(raw)
            }

            pub const fn raw(self) -> u64 {
                self.0
            }

            pub const fn is_zero(self) -> bool {
                self.0 == 0
            }

            pub fn parse(text: &str) -> Option<Self> {
                parse_guid(text).map(Self)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "0x{:016X}", self.0)
            }
        }
    };
}

define_guid_newtype!(
    MapGuid,
    "Strongly typed CASC map GUID used for all map-level logic and indexing."
);
define_guid_newtype!(
    HeroGuid,
    "Strongly typed CASC hero GUID used for all hero-level logic and indexing."
);
define_guid_newtype!(
    ModeGuid,
    "Strongly typed CASC game mode GUID used for all mode-level logic and indexing."
);
define_guid_newtype!(
    EntityGuid,
    "Strongly typed CASC entity definition GUID used for all entity-level logic and indexing."
);

/// Display-only wrapper for localized client-facing strings.
///
/// Intentionally does **not** implement `PartialEq<&str>`, `PartialEq<str>`, or
/// `Deref<Target = str>`, and does **not** expose `as_str()`, `contains()`, or
/// `to_ascii_lowercase()`, preventing accidental logic branching on display text.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalizedText(String);

impl LocalizedText {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Consume the wrapper exclusively for user-facing rendering or wire serialization.
    pub fn into_display_string(self) -> String {
        self.0
    }
}

impl fmt::Display for LocalizedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strong_guid_newtypes_parse_and_format_consistently() {
        let map = MapGuid::parse("0x0800000000000688").expect("parse map guid");
        let hero = HeroGuid::parse("0x02E0000000000042").expect("parse hero guid");
        let mode = ModeGuid::parse("0x0230000000000016").expect("parse mode guid");
        let ent = EntityGuid::new(0x0400_0000_0000_03CF);

        assert_eq!(map.to_string(), "0x0800000000000688");
        assert_eq!(hero.raw(), 0x02E0_0000_0000_0042);
        assert_eq!(mode.to_string(), "0x0230000000000016");
        assert_eq!(ent.to_string(), "0x04000000000003CF");
        assert!(HeroGuid::parse("not-a-guid").is_none());
    }

    #[test]
    fn localized_text_supports_display_without_string_matching_api() {
        let text = LocalizedText::new("__LOCALE_STRESS_好莱坞_ハリウッド__");
        assert!(!text.is_empty());
        assert_eq!(text.to_string(), "__LOCALE_STRESS_好莱坞_ハリウッド__");
        assert_eq!(
            text.into_display_string(),
            "__LOCALE_STRESS_好莱坞_ハリウッド__"
        );
        assert!(LocalizedText::default().is_empty());
    }
}
