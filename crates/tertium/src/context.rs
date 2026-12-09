//! Page-scoped updates and typed calls to host capabilities.

use crate::{Route, Updates, Value};
use serde::{Serialize, de::DeserializeOwned};
use std::{fmt, marker::PhantomData};
use tertium_session::{HostValue, NavigationMode, PageContext, RequestKind};

pub use tertium_session::RequestError;

/// An owned handle to the current page instance. This does not hold model data.
pub struct ActionContext<Model> {
    page: PageContext,
    model: PhantomData<fn() -> Model>,
}

impl<Model> Clone for ActionContext<Model> {
    fn clone(&self) -> Self {
        Self::__from_page(self.page.clone())
    }
}

impl<Model> ActionContext<Model> {
    #[doc(hidden)]
    pub fn __from_page(page: PageContext) -> Self {
        Self {
            page,
            model: PhantomData,
        }
    }

    /// Copy a committed value at a JSON Pointer. This does not read host drafts.
    pub fn read(&self, path: &str) -> Option<Value> {
        self.page.read(path)
    }

    /// Replace one value at a JSON Pointer in the current page model.
    pub fn patch(&self, path: impl Into<String>, value: Value) {
        self.update(vec![(path.into(), value)]);
    }

    /// Publish an ordered batch of updates for this page instance.
    pub fn update(&self, updates: Updates) {
        self.page.update(updates);
    }

    /// Request a destination in a new history entry.
    pub fn navigate(&self, destination: impl Into<Route>) {
        self.page.navigate(destination.into(), NavigationMode::Push);
    }

    /// Request a destination in the current history entry.
    pub fn replace(&self, destination: impl Into<Route>) {
        self.page
            .navigate(destination.into(), NavigationMode::Replace);
    }

    /// From the sign-in page, retry the pending destination or use the fallback.
    pub fn resume_after_sign_in(&self, fallback: impl Into<Route>) {
        self.page.resume_after_sign_in(fallback.into());
    }

    /// Get the host capabilities for this page.
    pub fn system(&self) -> System {
        System {
            page: self.page.clone(),
        }
    }

    /// Wait for a host delay response. A closed page cannot apply later updates.
    pub async fn delay(&self, ms: u32) -> Result<(), RequestError> {
        match self.page.request(RequestKind::Delay { ms }).await? {
            HostValue::Unit => Ok(()),
            _ => Err(RequestError::Unavailable),
        }
    }
}

/// Host capabilities scoped to a page instance.
#[derive(Clone)]
pub struct System {
    page: PageContext,
}

impl System {
    /// Get the app's local key-value store. Do not store secrets in it.
    pub fn storage(&self) -> Storage {
        Storage {
            page: self.page.clone(),
        }
    }
}

/// The app's local key-value store with Serde JSON values.
#[derive(Clone)]
pub struct Storage {
    page: PageContext,
}

/// Why a storage call failed. A missing key is not an error.
#[derive(Debug)]
pub enum StorageError {
    /// The key is blank or contains control characters.
    InvalidKey,
    /// The value could not be encoded as JSON.
    Encode(serde_json::Error),
    /// The stored value could not be decoded as the requested type.
    Decode(serde_json::Error),
    /// The host request failed, for example because storage was unavailable or full.
    Request(RequestError),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => f.write_str("Invalid storage key"),
            Self::Encode(error) => write!(f, "Cannot encode storage value: {error}"),
            Self::Decode(error) => write!(f, "Cannot decode storage value: {error}"),
            Self::Request(error) => write!(f, "Storage request failed: {error}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidKey => None,
            Self::Encode(error) | Self::Decode(error) => Some(error),
            Self::Request(error) => Some(error),
        }
    }
}

impl Storage {
    /// Build the storage capability for a generated startup adapter.
    #[doc(hidden)]
    pub fn __from_page(page: PageContext) -> Self {
        Self { page }
    }

    /// Read a typed value. An absent key returns `Ok(None)`.
    pub async fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, StorageError> {
        let key = storage_key(key)?;
        match self.request(RequestKind::StorageGet { key }).await? {
            HostValue::Value(value) => serde_json::from_str(&value)
                .map(Some)
                .map_err(StorageError::Decode),
            HostValue::Missing => Ok(None),
            HostValue::Unit => Err(StorageError::Request(RequestError::Unavailable)),
        }
    }

    /// Encode and store a value. Success means the host accepted the write.
    pub async fn set<T: Serialize + ?Sized>(
        &self,
        key: &str,
        value: &T,
    ) -> Result<(), StorageError> {
        let key = storage_key(key)?;
        let value = serde_json::to_string(value).map_err(StorageError::Encode)?;
        self.request_unit(RequestKind::StorageSet { key, value })
            .await
    }

    /// Remove a value. An absent key also returns success.
    pub async fn remove(&self, key: &str) -> Result<(), StorageError> {
        let key = storage_key(key)?;
        self.request_unit(RequestKind::StorageRemove { key }).await
    }

    async fn request(&self, kind: RequestKind) -> Result<HostValue, StorageError> {
        self.page.request(kind).await.map_err(StorageError::Request)
    }

    async fn request_unit(&self, kind: RequestKind) -> Result<(), StorageError> {
        match self.request(kind).await? {
            HostValue::Unit => Ok(()),
            _ => Err(StorageError::Request(RequestError::Unavailable)),
        }
    }
}

fn storage_key(key: &str) -> Result<String, StorageError> {
    if key.trim().is_empty() || key.chars().any(char::is_control) {
        return Err(StorageError::InvalidKey);
    }
    Ok(key.into())
}
