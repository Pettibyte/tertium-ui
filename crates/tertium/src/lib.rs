//! Rust authoring API for Tertium pages. This crate describes model and action
//! types; `tertium-session` owns dispatch and does not depend on these macros.
//!
//! ```
//! use tertium::{PageAccess, Updates, json};
//!
//! #[derive(tertium::PageModel)]
//! struct Model {
//!     status: String,
//! }
//!
//! struct Form;
//!
//! #[tertium::page(access = PageAccess::Public, model = Model)]
//! impl Form {
//!     fn submit(reference: String) -> Updates {
//!         vec![("/status".into(), json!(reference.trim()))]
//!     }
//! }
//! ```
//!
//! Each controller has its own Rust module. Tertium generates the module's
//! contract and action registration functions from the annotated `impl` block.
//!
//! An access policy is required even on pages without actions:
//!
//! ```compile_fail
//! struct Page;
//! #[tertium::page]
//! impl Page {}
//! ```
//!
//! Actions are synchronous associated functions with named, owned inputs:
//!
//! ```compile_fail
//! # use tertium::{PageAccess, Updates};
//! struct Page;
//! #[tertium::page(access = PageAccess::Public)]
//! impl Page {
//!     async fn submit() -> Updates { vec![] }
//! }
//! ```

/// Serde reexport for generated action payloads and app types.
pub use serde;
/// Construct JSON values for action updates.
pub use serde_json::json;
/// JSON object map and value types used in the compiler contract.
pub use serde_json::{Map, Value};
pub use tertium_macros::{PageModel, page};
pub use tertium_session::{
    APP_SESSION_VERSION, Action, ModelPatch, SessionError, TertiumAppSession,
};

/// Access policy declared by a page. This declaration does not enforce access
/// at runtime; route access checks are outside the authoring API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAccess {
    /// The route does not require sign-in.
    Public,
    /// The route requires sign-in.
    Authenticated,
}

/// Ordered model updates returned by a synchronous action. Each entry is a
/// JSON Pointer in the current surface and its replacement value.
pub type Updates = Vec<(String, Value)>;

/// Describes a model field or action parameter to the page compiler.
///
/// Derive this for structs with named fields. Descriptors use the Rust field
/// names, not names from custom serialization. If a struct is also an action
/// parameter, its `Deserialize` implementation must accept the same shape.
pub trait PageModel {
    /// Return a scalar name, an object of named fields, or a one-element array
    /// that describes the element type of a list.
    fn descriptor() -> Value;
}

// These names are part of the compiler contract; do not use Rust type names.
macro_rules! scalar_descriptors {
    ($kind:literal: $($ty:ty),+ $(,)?) => {
        $(impl PageModel for $ty {
            fn descriptor() -> Value {
                Value::String($kind.into())
            }
        })+
    };
}

scalar_descriptors!("string": String);
scalar_descriptors!("boolean": bool);
scalar_descriptors!("number": f32, f64);
scalar_descriptors!("integer": i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize);

impl<T: PageModel> PageModel for Vec<T> {
    fn descriptor() -> Value {
        Value::Array(vec![T::descriptor()])
    }
}

/// Support for generated code. Not part of the app-facing API.
#[doc(hidden)]
pub mod __private {
    use serde::de::{Deserialize, Deserializer, MapAccess, Visitor, value::MapAccessDeserializer};
    use std::{fmt, marker::PhantomData};

    /// Restricts a generated payload to a map. Serde structs alone also accept
    /// arrays as positional inputs, which are not part of the page contract.
    pub struct NamedPayload<T>(pub T);

    impl<'de, T: Deserialize<'de>> Deserialize<'de> for NamedPayload<T> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct MapOnly<T>(PhantomData<T>);

            impl<'de, T: Deserialize<'de>> Visitor<'de> for MapOnly<T> {
                type Value = NamedPayload<T>;

                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("an action context object")
                }

                fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                    T::deserialize(MapAccessDeserializer::new(map)).map(NamedPayload)
                }
            }

            deserializer.deserialize_map(MapOnly(PhantomData))
        }
    }
}
