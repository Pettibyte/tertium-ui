//! Page instances, host requests, and ordered batches within one app session.
//! Each dispatched event lets the runtime poll its pending Rust futures once.
//! If a future requests host work, the runtime returns the request in a batch.
//! The host starts the work and dispatches its result as another event. The
//! runtime does not call the host or schedule its own polls between events.

use crate::{
    Action, ModelPatch, NavigationMode, Route, RoutePage, RouteRequest, RouteState, SessionError,
    TertiumAppSession, routing::Intent,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    future::{Future, poll_fn},
    pin::Pin,
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
    task::{Context, Poll, Waker},
};

const LIMIT: usize = 64;
static NEXT_SESSION: AtomicU32 = AtomicU32::new(1);
type Task = Pin<Box<dyn Future<Output = ()>>>;
type Load = Box<dyn Fn(PageContext) -> Task>;
type Start = Box<dyn Fn(PageContext, Value) -> Result<Task, SessionError>>;
type Patches = Vec<(String, Value)>;
type Completion = Rc<Cell<Option<Result<HostValue, RequestError>>>>;

/// Versioned session inputs. The renderer supplies resolved action context.
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Event {
    Attached {
        page_instance_id: u32,
    },
    Action {
        page_instance_id: u32,
        name: String,
        surface_id: String,
        source_component_id: String,
        context: Value,
    },
    Lifecycle {
        foreground: bool,
    },
    Result {
        session_id: u32,
        page_instance_id: u32,
        request_id: u32,
        request_kind: RequestTag,
        outcome: Outcome,
    },
    /// Start a routed session. A missing path lets the app read a saved route.
    Startup {
        path: Option<String>,
    },
    /// Request a local path from a link, drawer, or history traversal.
    Navigate {
        path: String,
        mode: NavigationMode,
    },
    /// Confirm that the host applied the resolved history change.
    RouteCommit {
        request_id: u32,
    },
    Tick,
}

/// Supported host calls. The delay is a timer, not a network capability.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RequestKind {
    StorageGet {
        key: String,
    },
    StorageSet {
        key: String,
        value: String,
    },
    StorageRemove {
        key: String,
    },
    /// Ask the host to wait `ms` milliseconds before sending a result.
    /// The host can time out the request. Rust does not sleep on the UI thread.
    Delay {
        ms: u32,
    },
}

/// The expected result family for a request.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RequestTag {
    StorageGet,
    StorageSet,
    StorageRemove,
    Delay,
}

impl RequestKind {
    fn tag(&self) -> RequestTag {
        match self {
            Self::StorageGet { .. } => RequestTag::StorageGet,
            Self::StorageSet { .. } => RequestTag::StorageSet,
            Self::StorageRemove { .. } => RequestTag::StorageRemove,
            Self::Delay { .. } => RequestTag::Delay,
        }
    }
}

/// Result envelope from the host. Missing is distinct from success with a value.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Outcome {
    Ok {
        #[serde(default, deserialize_with = "present_string")]
        value: Option<String>,
    },
    Missing,
    Error {
        code: RequestError,
    },
}

fn present_string<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    // Unit success omits the field. A stored JSON null arrives as the string "null".
    String::deserialize(input).map(Some)
}

/// Successful values after the runtime checks the expected result family.
#[derive(Debug, PartialEq, Eq)]
pub enum HostValue {
    Unit,
    Value(String),
    Missing,
}

/// Terminal request errors. A failed or interrupted request is not replayed.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RequestError {
    Quota,
    Unavailable,
    Interrupted,
    Timeout,
    Capacity,
    Cancelled,
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Quota => "Host storage quota exceeded",
            Self::Unavailable => "Host request unavailable",
            Self::Interrupted => "Host request skipped during recovery",
            Self::Timeout => "Host request timed out",
            Self::Capacity => "Too many pending host requests",
            Self::Cancelled => "Host request cancelled",
        })
    }
}

impl std::error::Error for RequestError {}

/// A snapshot contains state only, never runnable host requests.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub session_id: u32,
    pub sequence: u32,
    pub page_instance_id: u32,
    pub surface_json: &'static str,
    pub rust_seeded: bool,
    pub model: Value,
}

/// One ordered transaction. Hosts apply updates before handing off requests.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
    pub session_id: u32,
    pub sequence: u32,
    pub updates: Vec<PagePatch>,
    pub requests: Vec<Request>,
    /// A resolved history change to report back exactly once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route_request: Option<RouteRequest>,
    /// A committed page or shell state to display.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route_page: Option<RoutePage>,
}

/// A patch belongs to a page instance, not just a reusable surface ID.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PagePatch {
    pub page_instance_id: u32,
    #[serde(flatten)]
    pub patch: ModelPatch,
}

/// Request data the host needs to start work and correlate its response.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub page_instance_id: u32,
    pub request_id: u32,
    #[serde(flatten)]
    pub kind: RequestKind,
}

/// A handle to the page's mailbox, not a borrow of the model.
#[derive(Clone)]
pub struct PageContext(Rc<RefCell<Mailbox>>);

impl PageContext {
    /// Copy a committed app value without borrowing the model across an await.
    pub fn read(&self, path: &str) -> Option<Value> {
        self.0.borrow().model.pointer(path).cloned()
    }

    /// Queue explicit model paths. An invalidated page cannot publish updates.
    pub fn update(&self, updates: Patches) {
        let mut mailbox = self.0.borrow_mut();
        if mailbox.live {
            mailbox.updates.extend(updates);
        }
    }

    /// Request typed navigation from this page instance.
    pub fn navigate(&self, route: Route, mode: NavigationMode) {
        self.queue_intent(Intent::Navigate(route, mode));
    }

    /// Request the pending route, or the fallback when no route is pending.
    pub fn resume_after_sign_in(&self, fallback: Route) {
        self.queue_intent(Intent::Resume(fallback));
    }

    fn queue_intent(&self, intent: Intent) {
        let mut mailbox = self.0.borrow_mut();
        if mailbox.live && mailbox.id != 0 {
            mailbox.intent = Some(intent);
        }
    }

    /// Queue typed host work on first poll and wait for its correlated result.
    pub async fn request(&self, kind: RequestKind) -> Result<HostValue, RequestError> {
        let completion = Rc::new(Cell::new(None));
        let id = {
            let mut mailbox = self.0.borrow_mut();
            if !mailbox.live {
                return Err(RequestError::Cancelled);
            }
            if mailbox.pending.len() >= LIMIT {
                return Err(RequestError::Capacity);
            }
            let id = mailbox
                .next_request
                .checked_add(1)
                .ok_or(RequestError::Capacity)?;
            mailbox.next_request = id;
            let tag = kind.tag();
            let page_instance_id = mailbox.id;
            mailbox.requests.push(Request {
                page_instance_id,
                request_id: id,
                kind,
            });
            mailbox.pending.insert(
                id,
                Pending {
                    tag,
                    sequence: 0,
                    completion: completion.clone(),
                },
            );
            id
        };
        let _wait = Wait {
            mailbox: &self.0,
            id,
        };
        poll_fn(|_| completion.take().map_or(Poll::Pending, Poll::Ready)).await
    }
}

// A dropped wait cannot leak a request slot or start work not yet handed off.
struct Wait<'a> {
    mailbox: &'a RefCell<Mailbox>,
    id: u32,
}
impl Drop for Wait<'_> {
    fn drop(&mut self) {
        let mut mailbox = self.mailbox.borrow_mut();
        mailbox.pending.remove(&self.id);
        mailbox
            .requests
            .retain(|request| request.request_id != self.id);
    }
}

#[derive(Default)]
struct Mailbox {
    id: u32,
    live: bool,
    next_request: u32,
    model: Value,
    updates: Patches,
    intent: Option<Intent>,
    requests: Vec<Request>,
    pending: BTreeMap<u32, Pending>,
}

struct Pending {
    tag: RequestTag,
    sequence: u32,
    completion: Completion,
}

pub(super) struct Page {
    session: u32,
    sequence: u32,
    recovered_through: u32,
    attached: bool,
    foreground: bool,
    seed: Option<Value>,
    context: PageContext,
    tasks: Vec<Task>,
    pub(super) load: Option<Load>,
    pub(super) actions: BTreeMap<&'static str, (&'static str, Start)>,
}

impl Page {
    pub(super) fn new() -> Result<Self, SessionError> {
        // Keep compatibility with Rust toolchains that predate the try_update name.
        #[allow(deprecated)]
        let session = NEXT_SESSION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| SessionError::Capacity)?;
        Ok(Self {
            session,
            sequence: 0,
            recovered_through: 0,
            attached: false,
            foreground: false,
            seed: None,
            context: Self::context(1, 0),
            tasks: Vec::new(),
            load: None,
            actions: BTreeMap::new(),
        })
    }

    fn context(id: u32, next_request: u32) -> PageContext {
        PageContext(Rc::new(RefCell::new(Mailbox {
            id,
            live: true,
            next_request,
            model: json!({}),
            ..Mailbox::default()
        })))
    }

    pub(super) fn bootstrap(&mut self) {
        // ID zero belongs to startup requests, never a page the host can attach.
        self.context = Self::context(0, 0);
    }

    pub(super) fn start_bootstrap<F: Future<Output = ()> + 'static>(
        &mut self,
        start: impl FnOnce(PageContext) -> F,
    ) {
        self.tasks.push(Box::pin(start(self.context.clone())));
    }

    pub(super) fn replace(&mut self) -> Result<(), SessionError> {
        let id = self.id().checked_add(1).ok_or(SessionError::Capacity)?;
        let next_request = self.context.0.borrow().next_request;
        self.invalidate();
        self.context = Self::context(id, next_request);
        self.seed = None;
        self.attached = false;
        Ok(())
    }

    fn id(&self) -> u32 {
        self.context.0.borrow().id
    }

    pub(super) fn invalidate(&mut self) {
        // Release the borrow before dropping tasks: their futures can own waits.
        {
            let mut mailbox = self.context.0.borrow_mut();
            mailbox.live = false;
            mailbox.requests.clear();
            mailbox.updates.clear();
            mailbox.intent = None;
            for (_, request) in std::mem::take(&mut mailbox.pending) {
                request.completion.set(Some(Err(RequestError::Cancelled)));
            }
        }
        self.tasks.clear();
    }

    fn result(
        &self,
        request_id: u32,
        kind: RequestTag,
        outcome: Outcome,
    ) -> Result<(), SessionError> {
        let mut mailbox = self.context.0.borrow_mut();
        let pending = mailbox
            .pending
            .get(&request_id)
            .ok_or(SessionError::WrongRequest)?;
        if pending.tag != kind {
            return Err(SessionError::WrongRequest);
        }
        let value = match (kind, outcome) {
            (RequestTag::StorageGet, Outcome::Ok { value: Some(value) }) => {
                Ok(HostValue::Value(value))
            }
            (RequestTag::StorageGet, Outcome::Missing) => Ok(HostValue::Missing),
            (kind, Outcome::Ok { value: None }) if kind != RequestTag::StorageGet => {
                Ok(HostValue::Unit)
            }
            (
                _,
                Outcome::Error {
                    code: code @ (RequestError::Unavailable | RequestError::Timeout),
                },
            ) => Err(code),
            (
                RequestTag::StorageSet,
                Outcome::Error {
                    code: RequestError::Quota,
                },
            ) => Err(RequestError::Quota),
            _ => return Err(SessionError::WrongRequest),
        };
        mailbox
            .pending
            .remove(&request_id)
            .unwrap()
            .completion
            .set(Some(value));
        Ok(())
    }
}

impl TertiumAppSession {
    /// Name the session from the host before accepting events, including across document loads.
    pub fn set_session_id(&mut self, id: u32) -> Result<(), SessionError> {
        self.surface_json()?;
        if self.page.sequence != 0 {
            return Err(SessionError::InvalidSequence);
        }
        self.page.session = id;
        Ok(())
    }

    /// Configure the Rust seed before the initial view attaches.
    pub fn set_seed(&mut self, seed: Value) -> Result<(), SessionError> {
        self.surface_json()?;
        if self.page.attached || !seed.is_object() {
            return Err(SessionError::InvalidSeed);
        }
        self.page.context.0.borrow_mut().model = seed.clone();
        self.page.seed = Some(seed);
        Ok(())
    }

    /// Register the startup hook for each instance of this page.
    pub fn register_load(
        &mut self,
        load: impl Fn(PageContext) -> Task + 'static,
    ) -> Result<(), SessionError> {
        self.surface_json()?;
        if self.page.attached || self.page.load.is_some() {
            return Err(SessionError::DuplicateAction);
        }
        self.page.load = Some(Box::new(load));
        Ok(())
    }

    /// Register an async action with a typed decoder and checked component source.
    pub fn register_async<T: DeserializeOwned>(
        &mut self,
        name: &'static str,
        source: &'static str,
        start: impl Fn(PageContext, T) -> Task + 'static,
    ) -> Result<(), SessionError> {
        let handlers = self.handlers.as_ref().ok_or(SessionError::Closed)?;
        if handlers.contains_key(name) || self.page.actions.contains_key(name) {
            return Err(SessionError::DuplicateAction);
        }
        self.page.actions.insert(
            name,
            (
                source,
                Box::new(move |ctx, value| {
                    let data =
                        serde_json::from_value(value).map_err(|_| SessionError::InvalidContext)?;
                    Ok(start(ctx, data))
                }),
            ),
        );
        Ok(())
    }

    /// Read the latest page state without dispatching or advancing a sequence.
    pub fn snapshot(&self) -> Result<Snapshot, SessionError> {
        if self
            .routing
            .as_ref()
            .is_some_and(|routing| !routing.has_page())
        {
            return Err(SessionError::WrongPage);
        }
        Ok(Snapshot {
            surface_json: self.surface_json()?,
            session_id: self.page.session,
            page_instance_id: self.page.id(),
            sequence: self.page.sequence,
            rust_seeded: self.page.seed.is_some(),
            model: self.page.context.0.borrow().model.clone(),
        })
    }

    /// Skip undelivered batches and interrupt their pending requests. Poll on the next event.
    pub fn recover(&mut self, watermark: u32) -> Result<Snapshot, SessionError> {
        if watermark > self.page.sequence || watermark < self.page.recovered_through {
            return Err(SessionError::InvalidSequence);
        }
        // Recovery only replays state. It cannot apply or undo a history change.
        if self
            .routing
            .as_ref()
            .is_some_and(|routing| routing.last_transition > watermark)
        {
            self.close();
            return Err(SessionError::InvalidSequence);
        }
        let snapshot = self.snapshot()?;
        self.page.recovered_through = snapshot.sequence;
        self.page
            .context
            .0
            .borrow_mut()
            .pending
            .retain(|_, request| {
                if request.sequence > watermark {
                    request.completion.set(Some(Err(RequestError::Interrupted)));
                    false
                } else {
                    true
                }
            });
        Ok(snapshot)
    }

    /// Replace the current page without ending its session. This is not navigation.
    pub fn reopen(&mut self) -> Result<Snapshot, SessionError> {
        self.snapshot()?;
        let id = self
            .page
            .id()
            .checked_add(1)
            .ok_or(SessionError::Capacity)?;
        let next_request = self.page.context.0.borrow().next_request;
        self.page.invalidate();
        self.page.context = Page::context(id, next_request);
        if let Some(seed) = &self.page.seed {
            self.page.context.0.borrow_mut().model = seed.clone();
        }
        self.page.attached = false;
        self.snapshot()
    }

    /// Process one event and publish the updates ready now. Pending work does not block dispatch.
    pub fn dispatch_event(&mut self, event: Event) -> Result<Batch, SessionError> {
        self.surface_json()?;
        let sequence = self
            .page
            .sequence
            .checked_add(1)
            .ok_or(SessionError::Capacity)?;
        let page_id = self.page.id();
        let mut route_request = None;
        let mut route_page = None;
        match event {
            Event::Startup { path } => route_request = self.startup(path)?,
            Event::Navigate { path, mode } => {
                let (request, cancel_saved) = self
                    .routing
                    .as_mut()
                    .ok_or(SessionError::InvalidRoute)?
                    .navigate(&path, mode)?;
                route_request = request;
                if cancel_saved {
                    self.page.invalidate();
                }
            }
            Event::RouteCommit { request_id } => route_page = Some(self.commit(request_id)?),
            Event::Attached { page_instance_id } => {
                if page_instance_id != page_id
                    || self
                        .routing
                        .as_ref()
                        .is_some_and(|routing| !routing.has_page())
                {
                    return Err(SessionError::WrongPage);
                }
                if !self.page.attached {
                    self.page.attached = true;
                    if let Some(load) = &self.page.load {
                        self.page.tasks.push(load(self.page.context.clone()));
                    }
                }
            }
            Event::Lifecycle { foreground } => self.page.foreground = foreground,
            Event::Result {
                session_id,
                page_instance_id,
                request_id,
                request_kind,
                outcome,
            } => {
                if session_id != self.page.session || page_instance_id != page_id {
                    return Err(SessionError::WrongPage);
                }
                self.page.result(request_id, request_kind, outcome)?;
            }
            Event::Action {
                page_instance_id,
                name,
                surface_id,
                source_component_id,
                context,
            } => {
                if page_instance_id != page_id || !self.page.attached {
                    return Err(SessionError::WrongPage);
                }
                if surface_id != self.surface_id {
                    return Err(SessionError::WrongSurface);
                }
                if let Some((source, start)) = self.page.actions.get(name.as_str()) {
                    if &source_component_id != source {
                        return Err(SessionError::WrongSource);
                    }
                    if self.page.tasks.len() >= LIMIT {
                        return Err(SessionError::Capacity);
                    }
                    self.page
                        .tasks
                        .push(start(self.page.context.clone(), context)?);
                } else {
                    let updates = self.dispatch(Action {
                        name,
                        surface_id,
                        source_component_id,
                        context,
                    })?;
                    self.page.context.update(
                        updates
                            .into_iter()
                            .map(|patch| (patch.path, patch.value))
                            .collect(),
                    );
                }
            }
            Event::Tick => {}
        }

        // A result event records the outcome before this pass, so the waiting
        // future can read it now. The no-op waker does not schedule another pass.
        let mut cx = Context::from_waker(Waker::noop());
        self.page
            .tasks
            .retain_mut(|future| future.as_mut().poll(&mut cx).is_pending());
        let intent = self.page.context.0.borrow_mut().intent.take();
        if let Some(routing) = &mut self.routing {
            if route_request.is_none() && route_page.is_none() {
                route_request = match intent {
                    Some(intent) => routing.intent(intent)?,
                    None => routing.finish_saved()?,
                };
            }
            if route_request.is_some() || route_page.is_some() {
                routing.last_transition = sequence;
            }
        }
        let mut mailbox = self.page.context.0.borrow_mut();
        let updates = std::mem::take(&mut mailbox.updates);
        if !updates.is_empty() {
            let mut model = mailbox.model.clone();
            for (path, value) in &updates {
                if let Err(error) = patch(&mut model, path, value.clone()) {
                    // An invalid app patch cannot produce a partially visible transaction.
                    drop(mailbox);
                    self.close();
                    return Err(error);
                }
            }
            mailbox.model = model;
        }
        let requests = std::mem::take(&mut mailbox.requests);
        for request in &requests {
            mailbox
                .pending
                .get_mut(&request.request_id)
                .unwrap()
                .sequence = sequence;
        }
        self.page.sequence = sequence;
        drop(mailbox);
        if let Some(route) = &mut route_page
            && route.state == RouteState::Page
        {
            route.page = Some(self.snapshot()?);
        }
        let updates = updates
            .into_iter()
            .map(|(path, value)| PagePatch {
                page_instance_id: page_id,
                patch: ModelPatch {
                    surface_id: self.surface_id.into(),
                    path,
                    value,
                },
            })
            .collect();
        Ok(Batch {
            session_id: self.page.session,
            sequence,
            updates,
            requests,
            route_request,
            route_page,
        })
    }
}

fn patch(model: &mut Value, path: &str, value: Value) -> Result<(), SessionError> {
    // Root replacement would overwrite host-owned edits and is not a page patch.
    let path = path.strip_prefix('/').ok_or(SessionError::InvalidPatch)?;
    let mut node = model;
    let mut segments = path.split('/').peekable();
    while let Some(segment) = segments.next() {
        let key = segment.replace("~1", "/").replace("~0", "~");
        match node {
            Value::Object(map) => {
                if segments.peek().is_none() {
                    map.insert(key, value);
                    return Ok(());
                }
                node = map.entry(key).or_insert_with(|| json!({}));
            }
            Value::Array(array) => {
                let index = key
                    .parse::<usize>()
                    .map_err(|_| SessionError::InvalidPatch)?;
                node = array.get_mut(index).ok_or(SessionError::InvalidPatch)?;
                if segments.peek().is_none() {
                    *node = value;
                    return Ok(());
                }
            }
            _ => return Err(SessionError::InvalidPatch),
        }
    }
    Err(SessionError::InvalidPatch)
}
