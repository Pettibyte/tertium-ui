//! Resolve route entry before the host changes history or creates a page.

use crate::{PageContext, Route, SessionError, Snapshot, TertiumAppSession, route::match_path};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, future::Future, pin::Pin, rc::Rc};

/// The app's decision for one route entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessDecision {
    /// Open the requested page.
    Allow,
    /// Go to the app's sign-in page before trying again.
    SignInRequired,
    /// Show access denied without creating the requested page.
    Forbidden,
}

/// How the host applies a resolved navigation to its history.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum NavigationMode {
    /// Add a history entry.
    Push,
    /// Change the current history entry.
    Replace,
    /// The host already shows the requested path.
    Traverse,
}

/// A checked route request. The host must report a commit with this ID.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteRequest {
    /// ID to send in the commit event.
    pub request_id: u32,
    /// Local path, not a URL reference. Apply it relative to the app origin, even if it starts with `//`.
    pub path: String,
    /// History behavior for this request.
    pub mode: NavigationMode,
}

/// What to show after the host reports a route commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteState {
    /// Mount the supplied page and acknowledge its attachment.
    Page,
    /// Show the shell's not-found state.
    NotFound,
    /// Show the shell's access-denied state.
    Forbidden,
}

/// The committed location and its initial page state, if any.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutePage {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<&'static str>,
    pub state: RouteState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Snapshot>,
}

/// Bind a checked pattern to its access check and page factory.
pub struct RouteSpec {
    pub pattern: &'static str,
    pub sign_in: bool,
    pub access: fn(&Route) -> Result<AccessDecision, SessionError>,
    pub surface_id: &'static str,
    pub surface_json: &'static str,
    pub configure: fn(&mut TertiumAppSession, &Route) -> Result<(), SessionError>,
}

/// The generated adapter supplies only storage to the app's startup callback.
pub type StartupHook = fn(PageContext) -> Pin<Box<dyn Future<Output = Option<Route>>>>;

type Saved = Rc<Cell<Option<Option<Route>>>>;

pub(super) enum Intent {
    Navigate(Route, NavigationMode),
    Resume(Route),
}

pub(super) struct Routing {
    routes: &'static [RouteSpec],
    saved: Option<StartupHook>,
    resolving_saved: Option<Saved>,
    started: bool,
    next_request: u32,
    request: Option<Entry>,
    active: Option<Route>,
    resume: Option<Route>,
    pub(super) last_transition: u32,
}

struct Entry {
    request: RouteRequest,
    route: Option<Route>,
    state: RouteState,
}

impl Routing {
    pub(super) fn has_page(&self) -> bool {
        self.active.is_some()
    }

    fn spec(&self, route: &Route) -> Option<&'static RouteSpec> {
        self.routes
            .iter()
            .find(|spec| spec.pattern == route.pattern())
    }

    fn find(&self, path: &str) -> Option<Route> {
        match_path(self.routes.iter().map(|spec| spec.pattern), path)
    }

    fn checked_path(&self, route: &Route) -> Option<String> {
        route
            .path()
            .filter(|path| self.find(path).as_ref() == Some(route))
    }

    fn publish(
        &mut self,
        path: String,
        mode: NavigationMode,
        route: Option<Route>,
        state: RouteState,
    ) -> Result<RouteRequest, SessionError> {
        self.next_request = self
            .next_request
            .checked_add(1)
            .ok_or(SessionError::Capacity)?;
        let request = RouteRequest {
            request_id: self.next_request,
            path,
            mode,
        };
        self.request = Some(Entry {
            request: request.clone(),
            route,
            state,
        });
        Ok(request)
    }

    fn check(
        &mut self,
        route: Route,
        path: String,
        mode: NavigationMode,
        resuming: bool,
    ) -> Result<Option<RouteRequest>, SessionError> {
        let spec = self.spec(&route).ok_or(SessionError::InvalidRoute)?;
        let (path, mode, route, state) = match (spec.access)(&route)? {
            AccessDecision::Allow => (path, mode, Some(route), RouteState::Page),
            AccessDecision::Forbidden => (path, mode, None, RouteState::Forbidden),
            AccessDecision::SignInRequired => {
                let sign_in = self
                    .routes
                    .iter()
                    .find(|spec| spec.sign_in)
                    .ok_or(SessionError::InvalidRoute)?;
                self.resume = Some(route);
                if resuming {
                    // Stay on sign-in. A commit from a superseded request cannot leave it.
                    self.request = None;
                    return Ok(None);
                }
                let mode = if mode == NavigationMode::Push {
                    mode
                } else {
                    NavigationMode::Replace
                };
                (
                    sign_in.pattern.into(),
                    mode,
                    Some(Route::new(sign_in.pattern, [])),
                    RouteState::Page,
                )
            }
        };
        self.publish(path, mode, route, state).map(Some)
    }

    fn url(
        &mut self,
        path: &str,
        mode: NavigationMode,
    ) -> Result<Option<RouteRequest>, SessionError> {
        // Empty segments cannot match a route, but the host can display them on a not-found path.
        if !path.starts_with('/') || path.contains('\\') || path.chars().any(char::is_control) {
            return Err(SessionError::InvalidRoute);
        }
        match self.find(path) {
            Some(route) => self.check(route, path.into(), mode, false),
            None => self
                .publish(path.into(), mode, None, RouteState::NotFound)
                .map(Some),
        }
    }

    pub(super) fn navigate(
        &mut self,
        path: &str,
        mode: NavigationMode,
    ) -> Result<(Option<RouteRequest>, bool), SessionError> {
        if !self.started {
            return Err(SessionError::InvalidRoute);
        }
        let request = self.url(path, mode)?;
        // A new explicit link takes precedence over an in-flight saved-route lookup.
        Ok((request, self.resolving_saved.take().is_some()))
    }

    pub(super) fn intent(&mut self, intent: Intent) -> Result<Option<RouteRequest>, SessionError> {
        match intent {
            Intent::Navigate(route, mode) => {
                let path = self
                    .checked_path(&route)
                    .ok_or(SessionError::InvalidRoute)?;
                self.check(route, path, mode, false)
            }
            Intent::Resume(fallback) => {
                if !self
                    .active
                    .as_ref()
                    .and_then(|route| self.spec(route))
                    .is_some_and(|spec| spec.sign_in)
                {
                    return Err(SessionError::WrongPage);
                }
                let route = self.resume.take().unwrap_or(fallback);
                let path = self
                    .checked_path(&route)
                    .ok_or(SessionError::InvalidRoute)?;
                self.check(route, path, NavigationMode::Replace, true)
            }
        }
    }

    pub(super) fn finish_saved(&mut self) -> Result<Option<RouteRequest>, SessionError> {
        let Some(saved) = self
            .resolving_saved
            .as_ref()
            .and_then(|result| result.take())
        else {
            return Ok(None);
        };
        self.resolving_saved = None;
        if let Some((route, path)) =
            saved.and_then(|route| self.checked_path(&route).map(|path| (route, path)))
        {
            self.check(route, path, NavigationMode::Replace, false)
        } else {
            self.url("/", NavigationMode::Traverse)
        }
    }
}

impl TertiumAppSession {
    /// Open a route-based session. No page is created until the first route commit.
    pub fn open_routed(
        version: u32,
        routes: &'static [RouteSpec],
        saved: Option<StartupHook>,
    ) -> Result<Self, SessionError> {
        let mut session = Self::open(version, "", "")?;
        let mut sign_in = false;
        for (index, spec) in routes.iter().enumerate() {
            if routes[..index]
                .iter()
                .any(|other| other.pattern == spec.pattern)
            {
                return Err(SessionError::InvalidRoute);
            }
            if spec.sign_in {
                let route = Route::new(spec.pattern, []);
                if sign_in || route.path().is_none() {
                    return Err(SessionError::InvalidRoute);
                }
                sign_in = true;
            }
        }
        session.page.bootstrap();
        session.routing = Some(Routing {
            routes,
            saved,
            resolving_saved: None,
            started: false,
            next_request: 0,
            request: None,
            active: None,
            resume: None,
            last_transition: 0,
        });
        Ok(session)
    }

    pub(super) fn startup(
        &mut self,
        path: Option<String>,
    ) -> Result<Option<RouteRequest>, SessionError> {
        let routing = self.routing.as_mut().ok_or(SessionError::InvalidRoute)?;
        if routing.started {
            return Err(SessionError::InvalidRoute);
        }
        let request = if let Some(path) = path {
            routing.url(&path, NavigationMode::Traverse)?
        } else if let Some(saved) = routing.saved {
            let result = Rc::new(Cell::new(None));
            routing.resolving_saved = Some(result.clone());
            self.page.start_bootstrap(move |context| async move {
                result.set(Some(saved(context).await))
            });
            None
        } else {
            routing.url("/", NavigationMode::Traverse)?
        };
        routing.started = true;
        Ok(request)
    }

    pub(super) fn commit(&mut self, id: u32) -> Result<RoutePage, SessionError> {
        let routing = self
            .routing
            .as_mut()
            .ok_or(SessionError::WrongRouteRequest)?;
        if routing
            .request
            .as_ref()
            .map(|entry| entry.request.request_id)
            != Some(id)
        {
            return Err(SessionError::WrongRouteRequest);
        }
        let entry = routing.request.take().expect("checked request ID");
        let spec = entry.route.as_ref().and_then(|route| routing.spec(route));
        if !spec.is_some_and(|spec| spec.sign_in) {
            routing.resume = None;
        }
        routing.active = entry.route;
        let route = routing.active.clone();
        self.page.replace()?;
        self.page.actions.clear();
        self.page.load = None;
        self.handlers.as_mut().expect("open session").clear();
        if let Some((spec, route)) = spec.zip(route.as_ref()) {
            self.surface_id = spec.surface_id;
            self.surface_json = spec.surface_json;
            if let Err(error) = (spec.configure)(self, route) {
                // The host has changed history and cannot safely recover the old page.
                self.close();
                return Err(error);
            }
        }
        Ok(RoutePage {
            path: entry.request.path,
            pattern: route.as_ref().map(Route::pattern),
            state: entry.state,
            page: None, // Capture the snapshot after this event advances the sequence.
        })
    }
}
