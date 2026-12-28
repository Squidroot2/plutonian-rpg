/// Declare a domain's identifier: a [`ContentId`](super::ContentId) that only
/// resolves against that domain's catalog.
///
/// To convert another family, declare its ID here, type the catalog's `id`
/// field and every field that refers to it, check those references in the
/// catalog's `validate_references`, and keep the wire form of saves a string.
/// Add associated constants only for keys that Rust mechanics name,
/// and list those as hooks the catalog must supply.
macro_rules! catalog_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            serde::Deserialize,
            bitcode::Encode,
            bitcode::Decode,
        )]
        #[serde(transparent)]
        pub struct $name($crate::content::ContentId);

        impl $name {
            /// A key named by Rust. Authored keys go through [`Self::parse`].
            pub const fn new(key: &str) -> Self {
                Self($crate::content::ContentId::new(key))
            }

            pub fn parse(key: &str) -> Result<Self, String> {
                $crate::content::ContentId::parse(key).map(Self)
            }

            pub const fn id(self) -> $crate::content::ContentId {
                self.0
            }

            /// The stable authored key, which saves and catalogs use.
            pub fn key(&self) -> &str {
                self.0.as_str()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(output)
            }
        }

        impl std::fmt::Debug for $name {
            fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(output)
            }
        }
    };
}

pub(crate) use catalog_id;
