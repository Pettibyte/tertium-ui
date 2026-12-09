//! The reusable Tertium runtime: the Tertium app session.
//!
//! A session is one instance of the runtime, from the moment a host opens it
//! until that host closes it. It owns the app's startup surface and its action
//! handlers. It never calls back into the host: the host asks for the startup
//! surface, sends actions in order, and applies the patches it gets back.
//!
//! This crate holds no app rules and no platform bindings. App crates such as
//! `samples/validation-form` register handlers here; `hosts/web/bridge` adapts
//! this interface to WASM. See the app session contract in `docs/Plan.md`
//! (Milestone 1) and the session boundary note in `docs/Multi-Language.md`.

mod page;
mod route;
mod routing;

pub use page::{
    Batch, Event, HostValue, Outcome, PageContext, RequestError, RequestKind, RequestTag, Snapshot,
};
pub use route::{Route, RouteTable};
pub use routing::{
    AccessDecision, NavigationMode, RoutePage, RouteRequest, RouteSpec, RouteState, StartupHook,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, error::Error, fmt};

/// Version of the app session contract. A host passes its version to
/// [`TertiumAppSession::open`], and a mismatch opens nothing.
///
/// This is not the A2UI wire version. The wire version lives in the surface
/// message below and changes on a different schedule.
pub const APP_SESSION_VERSION: u32 = 3;

/// One action from the host, as its renderer reported it.
///
/// The camelCase field names match an A2UI action event, so a host forwards
/// what it received without renaming. `context` holds the action context with
/// its `@path` bindings already resolved by the renderer.
///
/// Unknown fields are rejected, not ignored. A host that adds a field, such as
/// the `timestamp` in the sample fixtures, fails at the boundary instead of
/// passing a contract the app never checked.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub name: String,
    pub surface_id: String,
    pub source_component_id: String,
    pub context: Value,
}

/// One data model update the host must apply.
///
/// A patch is deliberately not an A2UI message. Each host converts it to the
/// form its own renderer wants; the Web adapter wraps it as `updateDataModel`.
/// `path` is a JSON Pointer into the surface data model, such as `/status`.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPatch {
    pub surface_id: String,
    pub path: String,
    pub value: Value,
}

/// Why a session refused to open, to register, or to dispatch.
///
/// Rejections are values, never panics, so malformed input from any host cannot
/// take an app down. The text of [`fmt::Display`] is what a browser console
/// shows after the WASM bridge turns it into a string, so keep it readable.
#[derive(Debug, PartialEq, Eq)]
pub enum SessionError {
    VersionMismatch,
    Closed,
    WrongSurface,
    UnknownAction,
    WrongSource,
    InvalidContext,
    DuplicateAction,
    InvalidSeed,
    InvalidPatch,
    WrongPage,
    WrongRequest,
    Capacity,
    InvalidSequence,
    /// The destination or route configuration is invalid.
    InvalidRoute,
    /// This route request is not waiting for a commit.
    WrongRouteRequest,
}

// One short sentence per variant: enough for a console, no stack detail.
impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::VersionMismatch => "Unsupported Tertium app session version",
            Self::Closed => "Tertium app session is closed",
            Self::WrongSurface => "Action targets another surface",
            Self::UnknownAction => "Unknown action",
            Self::WrongSource => "Unexpected action source component",
            Self::InvalidContext => "Invalid action context",
            Self::DuplicateAction => "Duplicate action registration",
            Self::InvalidSeed => "Invalid initial page model",
            Self::InvalidPatch => "Invalid page model patch",
            Self::WrongPage => "Event targets a closed page or session",
            Self::WrongRequest => "Result does not match a pending request",
            Self::Capacity => "Session capacity exceeded",
            Self::InvalidSequence => "Invalid recovery sequence",
            Self::InvalidRoute => "Invalid route",
            Self::WrongRouteRequest => "Route request is not pending",
        })
    }
}

impl Error for SessionError {}

// A registered handler with its input type erased, so handlers of different
// input types share one map. The context is decoded here, at dispatch time, so
// a wrong payload becomes InvalidContext rather than a panic inside the app.
type Handler = Box<dyn FnMut(Value) -> Result<Vec<(String, Value)>, SessionError>>;

/// One open instance of the runtime. Open a separate session per host instance;
/// sessions share no state, so closing one cannot disturb another.
///
/// `handlers` doubles as the open/closed flag: `None` means closed. Closing
/// drops the handlers, which releases whatever they captured.
///
/// The surface and the ids are `&'static str` so an app can embed its screen
/// with `include_str!` and pay no copy. That is why `open` and `register` take
/// `'static` ids.
pub struct TertiumAppSession {
    surface_json: &'static str,
    surface_id: &'static str,
    handlers: Option<HashMap<&'static str, (&'static str, Handler)>>,
    page: page::Page,
    routing: Option<routing::Routing>,
}

impl TertiumAppSession {
    /// Open a session for `surface_id` and its startup surface.
    ///
    /// Fails when `version` is not [`APP_SESSION_VERSION`]. The surface is not
    /// parsed here; the host hands it to its renderer, and
    /// `scripts/check-a2ui.py` is the offline check for it.
    pub fn open(
        version: u32,
        surface_id: &'static str,
        surface_json: &'static str,
    ) -> Result<Self, SessionError> {
        if version != APP_SESSION_VERSION {
            return Err(SessionError::VersionMismatch);
        }
        Ok(Self {
            surface_json,
            surface_id,
            handlers: Some(HashMap::new()),
            page: page::Page::new()?,
            routing: None,
        })
    }

    /// The app's startup surface message, returned byte for byte.
    ///
    /// Returns [`SessionError::Closed`] after [`Self::close`], so a late host
    /// cannot render a surface from a dead session.
    pub fn surface_json(&self) -> Result<&'static str, SessionError> {
        self.handlers.as_ref().ok_or(SessionError::Closed)?;
        Ok(self.surface_json)
    }

    /// Register the handler for one action name.
    ///
    /// `name` and `source_component_id` must match the `action.event` of a
    /// component in the startup surface. `name` is what [`Self::dispatch`]
    /// looks up, and `source_component_id` is checked on every dispatch, so an
    /// action can only arrive from the component that declares it.
    ///
    /// `T` is the app's own input type, decoded from the action context. The
    /// handler returns `(path, value)` pairs, where `path` is a JSON Pointer in
    /// this surface. A duplicate name is an error, because it would otherwise
    /// hide a wiring mistake. A closed session refuses registration.
    pub fn register<T: DeserializeOwned>(
        &mut self,
        name: &'static str,
        source_component_id: &'static str,
        mut handle: impl FnMut(T) -> Vec<(String, Value)> + 'static,
    ) -> Result<(), SessionError> {
        let handlers = self.handlers.as_mut().ok_or(SessionError::Closed)?;
        if self.page.actions.contains_key(name) {
            return Err(SessionError::DuplicateAction);
        }
        let std::collections::hash_map::Entry::Vacant(entry) = handlers.entry(name) else {
            return Err(SessionError::DuplicateAction);
        };
        entry.insert((
            source_component_id,
            Box::new(move |context| {
                let input =
                    serde_json::from_value(context).map_err(|_| SessionError::InvalidContext)?;
                Ok(handle(input))
            }),
        ));
        Ok(())
    }

    /// Run one action and return the model patches it produced.
    ///
    /// The checks run in order and stop at the first failure: open session,
    /// target surface, known action, expected source component, then the
    /// handler. A rejected action applies nothing.
    ///
    /// A handler returns paths only. This fills in the session's own surface id,
    /// so a handler cannot patch a surface it does not own.
    pub fn dispatch(&mut self, action: Action) -> Result<Vec<ModelPatch>, SessionError> {
        let handlers = self.handlers.as_mut().ok_or(SessionError::Closed)?;
        if action.surface_id != self.surface_id {
            return Err(SessionError::WrongSurface);
        }
        let (source_component_id, handle) = handlers
            .get_mut(action.name.as_str())
            .ok_or(SessionError::UnknownAction)?;
        if action.source_component_id != *source_component_id {
            return Err(SessionError::WrongSource);
        }
        handle(action.context).map(|updates| {
            updates
                .into_iter()
                .map(|(path, value)| ModelPatch {
                    surface_id: self.surface_id.into(),
                    path,
                    value,
                })
                .collect()
        })
    }

    /// Close the session. Calling this twice is fine.
    ///
    /// Later calls to [`Self::surface_json`] and [`Self::dispatch`] report
    /// [`SessionError::Closed`] and change nothing.
    pub fn close(&mut self) {
        self.page.invalidate();
        self.page.actions.clear();
        self.page.load = None;
        self.routing = None;
        self.handlers = None;
    }
}

use serde::de::DeserializeOwned;
