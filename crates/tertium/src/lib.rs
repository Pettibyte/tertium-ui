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
//! Set `seed = rust` to use the model's serialized `Default` instead of JSON
//! `dataModel`. A `model` declaration on its own does not change the seed.
//! Async handlers take an owned `ActionContext<Model>` and return `()`.
//! The optional async `load` hook runs after the initial view attaches.
//!
//! ```
//! use tertium::{ActionContext, PageAccess, PageModel, json, serde};
//!
//! #[derive(Default, PageModel, serde::Serialize)]
//! #[serde(crate = "tertium::serde")]
//! struct Model { status: String }
//! struct Page;
//!
//! #[tertium::page(access = PageAccess::Public, model = Model, seed = rust)]
//! impl Page {
//!     async fn load(ctx: ActionContext<Model>) {
//!         ctx.patch("/status", json!("Ready"));
//!     }
//!
//!     async fn submit(ctx: ActionContext<Model>, message: String) {
//!         ctx.patch("/status", json!(message));
//!     }
//! }
//! ```
//!
//! The load hook cannot accept a payload:
//!
//! ```compile_fail
//! # use tertium::{ActionContext, PageAccess, PageModel};
//! # #[derive(PageModel)]
//! # struct Model { status: String }
//! # struct Page;
//! #[tertium::page(access = PageAccess::Public, model = Model)]
//! impl Page {
//!     async fn load(ctx: ActionContext<Model>, message: String) {}
//! }
//! ```
//!
//! Async handlers cannot borrow the context or use another page's model:
//!
//! ```compile_fail
//! # use tertium::{ActionContext, PageAccess, PageModel};
//! # #[derive(PageModel)]
//! # struct Model { status: String }
//! # struct Page;
//! #[tertium::page(access = PageAccess::Public, model = Model)]
//! impl Page {
//!     async fn submit(ctx: &ActionContext<Model>) {}
//! }
//! ```
//!
//! ```compile_fail
//! # use tertium::{ActionContext, PageAccess, PageModel};
//! # #[derive(PageModel)]
//! # struct Model { status: String }
//! # struct Other;
//! # struct Page;
//! #[tertium::page(access = PageAccess::Public, model = Model)]
//! impl Page {
//!     async fn load(ctx: ActionContext<Other>) {}
//! }
//! ```
//!
//! Async updates go through the context, not the return value:
//!
//! ```compile_fail
//! # use tertium::{ActionContext, PageAccess, PageModel, Updates};
//! # #[derive(PageModel)]
//! # struct Model { status: String }
//! # struct Page;
//! #[tertium::page(access = PageAccess::Public, model = Model)]
//! impl Page {
//!     async fn submit(ctx: ActionContext<Model>) -> Updates { vec![] }
//! }
//! ```
//!
//! An authenticated page needs a synchronous access hook:
//!
//! ```compile_fail
//! use tertium::PageAccess;
//! struct Page;
//! #[tertium::page(access = PageAccess::Authenticated)]
//! impl Page {}
//! ```
//!
//! A sign-in page must be public:
//!
//! ```compile_fail
//! use tertium::{AccessDecision, PageAccess};
//! struct Page;
//! #[tertium::page(access = PageAccess::Authenticated, sign_in = true)]
//! impl Page {
//!     fn access() -> AccessDecision { AccessDecision::Allow }
//! }
//! ```

mod context;

pub use context::{ActionContext, RequestError, Storage, StorageError, System};

/// Serde reexport for generated action payloads and app types.
pub use serde;
/// Construct JSON values for action updates.
pub use serde_json::json;
/// JSON object map and value types used in the compiler contract.
pub use serde_json::{Map, Value};
pub use tertium_macros::{PageModel, page};
pub use tertium_session::{
    APP_SESSION_VERSION, AccessDecision, Action, ModelPatch, Route, RouteSpec, RouteTable,
    SessionError, StartupHook, TertiumAppSession,
};

/// Access policy declared by a page. An authenticated page supplies a policy hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageAccess {
    /// The route does not require sign-in.
    Public,
    /// The route requires sign-in.
    Authenticated,
}

/// Ordered model updates for an action or load hook. Each entry is a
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
    use serde::{
        Serialize,
        de::{Deserialize, Deserializer, MapAccess, Visitor, value::MapAccessDeserializer},
    };
    use std::{fmt, marker::PhantomData};

    /// Create the initial model for a Rust-seeded page.
    pub fn rust_seed<T: Default + Serialize>() -> serde_json::Result<crate::Value> {
        serde_json::to_value(T::default())
    }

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
