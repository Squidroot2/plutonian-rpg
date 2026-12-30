use serde::{Deserialize, Deserializer, de::Error as _};
use std::fmt;

/// Maximum byte length for authored IDs, which fits the fixed-size inline
/// representation of [`ContentId`] while keeping the accepted ID limit explicit.
/// IDs are ASCII, so this is also their maximum character count; checkpoints
/// serialize them as strings rather than storing the padded representation.
const MAX_ID_BYTES: usize = 48;

/// A short authored ID. Its inline representation keeps inventory and encounter keys copyable.
/// Checkpoint schemas encode these IDs as strings.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, bitcode::Encode, bitcode::Decode)]
pub struct ContentId([u8; MAX_ID_BYTES]);

impl ContentId {
    pub const fn new(id: &str) -> Self {
        let bytes = id.as_bytes();
        assert!(
            bytes.len() <= MAX_ID_BYTES,
            "built-in content ID is too long"
        );
        let mut value = [0; MAX_ID_BYTES];
        let mut i = 0;
        while i < bytes.len() {
            value[i] = bytes[i];
            i += 1;
        }
        Self(value)
    }

    pub fn parse(id: &str) -> Result<Self, String> {
        if id.is_empty()
            || id.len() > MAX_ID_BYTES
            || !id.as_bytes()[0].is_ascii_lowercase()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(format!(
                "Invalid content ID {id:?}. Use 1–{MAX_ID_BYTES} lowercase ASCII letters, digits or underscores, starting with a letter."
            ));
        }
        Ok(Self::new(id))
    }

    pub fn as_str(&self) -> &str {
        let end = self
            .0
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(MAX_ID_BYTES);
        std::str::from_utf8(&self.0[..end]).expect("content IDs contain only ASCII")
    }
}

impl fmt::Debug for ContentId {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(output)
    }
}

impl fmt::Display for ContentId {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ContentId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(deserializer)?).map_err(D::Error::custom)
    }
}

/// Declare a domain's identifier: a [`ContentId`] that only resolves against
/// that domain's catalog.
/// The calling crate must depend on `plutonian-content` under its own name.
///
/// To convert another family, declare its ID with this, type the catalog's `id`
/// field and every field that refers to it, check those references in the
/// catalog's `validate_references`, and keep the wire form of saves a string.
/// Add associated constants only for keys that Rust mechanics name,
/// and list those as hooks the catalog must supply.
#[macro_export]
macro_rules! catalog_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            ::core::clone::Clone,
            ::core::marker::Copy,
            ::core::cmp::PartialEq,
            ::core::cmp::Eq,
            ::core::cmp::PartialOrd,
            ::core::cmp::Ord,
            ::core::hash::Hash,
            $crate::__private::serde::Deserialize,
            $crate::__private::bitcode::Encode,
            $crate::__private::bitcode::Decode,
        )]
        #[serde(crate = "::plutonian_content::__private::serde", transparent)]
        #[bitcode(crate = "::plutonian_content::__private::bitcode")]
        pub struct $name($crate::ContentId);

        impl $name {
            /// A key named by Rust. Authored keys go through [`Self::parse`].
            pub const fn new(key: &str) -> Self {
                Self($crate::ContentId::new(key))
            }

            pub fn parse(
                key: &str,
            ) -> ::core::result::Result<Self, ::std::string::String> {
                $crate::ContentId::parse(key).map(Self)
            }

            pub const fn id(self) -> $crate::ContentId {
                self.0
            }

            /// The stable authored key, which saves and catalogs use.
            pub fn key(&self) -> &str {
                self.0.as_str()
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, output: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Display::fmt(&self.0, output)
            }
        }

        impl ::std::fmt::Debug for $name {
            fn fmt(&self, output: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                ::std::fmt::Debug::fmt(&self.0, output)
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use crate::ContentId;

    catalog_id!(SampleId);

    #[test]
    fn declared_ids_parse_authored_keys_as_their_content_ids() {
        for (authored, accepted) in [
            (r#""relay_pike_2""#, true),
            (r#""""#, false),
            (r#""2_pike""#, false),
            (r#""Relay""#, false),
        ] {
            assert_eq!(
                ron::from_str::<SampleId>(authored).is_ok(),
                accepted,
                "{authored}"
            );
        }
        let id = SampleId::parse("pike").expect("a valid key");
        assert_eq!(id, SampleId::new("pike"));
        assert_eq!((id.key(), id.id()), ("pike", ContentId::new("pike")));
    }
}
