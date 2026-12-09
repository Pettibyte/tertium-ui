//! Approval list controller. The fixture uses a timer, not a network service.

use crate::{SAVED_ROUTE_KEY, routes};
use tertium::{ActionContext, PageAccess, RequestError, StorageError, json};

const FILTER_KEY: &str = "approval-filter";
const LOADING: &str = "Loading approvals…";
const RETRY: &str = "Could not load approvals. Select Refresh to retry.";

#[derive(Default, tertium::PageModel, tertium::serde::Serialize)]
#[serde(crate = "tertium::serde")]
struct Model {
    filter: String,
    rows: Vec<Row>,
    status: String,
    storage_status: String,
}

#[derive(tertium::PageModel, tertium::serde::Serialize)]
#[serde(crate = "tertium::serde")]
struct Row {
    id: String,
    label: String,
}

struct ApprovalList;

#[tertium::page(access = PageAccess::Public, model = Model, seed = rust)]
impl ApprovalList {
    async fn load(ctx: ActionContext<Model>) {
        // Reserve the list request before reading storage. Refresh cannot race startup.
        ctx.patch("/status", json!(LOADING));
        let filter = match ctx.system().storage().get::<String>(FILTER_KEY).await {
            Ok(Some(filter)) => {
                ctx.patch("/filter", json!(&filter));
                filter
            }
            Ok(None) => String::new(),
            Err(_) => {
                ctx.patch("/storage_status", json!("Could not read the saved filter."));
                String::new()
            }
        };
        complete_list(&ctx, &filter, false).await;
    }

    async fn refresh(ctx: ActionContext<Model>, filter: String) {
        // The status is app-owned. The filter arrives as an owned copy of the live draft.
        let status = ctx.read("/status");
        if status.as_ref().and_then(|value| value.as_str()) == Some(LOADING) {
            return;
        }
        let retrying = status.as_ref().and_then(|value| value.as_str()) == Some(RETRY);
        ctx.patch("/status", json!(LOADING));
        complete_list(&ctx, &filter, retrying).await;
    }

    async fn open_request(ctx: ActionContext<Model>, request_id: String) {
        if let Ok(request_id) = routes::ApprovalsDetailRequestId::try_from(request_id) {
            ctx.navigate(routes::ApprovalsDetail { request_id });
        }
    }

    async fn save_route(ctx: ActionContext<Model>) {
        let route: tertium::Route = routes::Approvals.into();
        let path = route.path().expect("the list has a concrete path");
        let message = match ctx.system().storage().set(SAVED_ROUTE_KEY, &path).await {
            Ok(()) => "Approval list saved as the start page.",
            Err(_) => "Could not save the start page.",
        };
        ctx.patch("/storage_status", json!(message));
    }

    async fn save_filter(ctx: ActionContext<Model>, filter: String) {
        let message = match ctx.system().storage().set(FILTER_KEY, &filter).await {
            Ok(()) => "Filter saved.",
            Err(StorageError::Request(RequestError::Quota)) => "Storage is full. Filter not saved.",
            Err(StorageError::Request(RequestError::Unavailable)) => {
                "Storage is unavailable. Filter not saved."
            }
            Err(_) => "Could not save the filter.",
        };
        ctx.patch("/storage_status", json!(message));
    }

    async fn forget_filter(ctx: ActionContext<Model>) {
        let message = match ctx.system().storage().remove(FILTER_KEY).await {
            Ok(()) => "Saved filter removed.",
            Err(_) => "Could not remove the saved filter.",
        };
        ctx.patch("/storage_status", json!(message));
    }
}

async fn complete_list(ctx: &ActionContext<Model>, filter: &str, retrying: bool) {
    let filter = filter.trim().to_ascii_lowercase();
    let delay_ms = if filter == "slow" { 2000 } else { 40 };
    let result = if ctx.delay(delay_ms).await.is_ok() {
        fixture(&filter, retrying)
    } else {
        Err(())
    };
    let (rows, status) = match result {
        Ok(rows) if rows.is_empty() => (rows, "No approvals found."),
        Ok(rows) => (rows, "Approvals loaded."),
        Err(()) => (Vec::new(), RETRY),
    };
    // Never patch the filter when a list completes. The view owns the live draft.
    ctx.update(vec![
        ("/rows".into(), json!(rows)),
        ("/status".into(), json!(status)),
    ]);
}

fn fixture(filter: &str, retrying: bool) -> Result<Vec<Row>, ()> {
    let ids: &[&str] = match filter {
        "" => &["laptop-42", "travel-17"],
        "laptop" => &["laptop-42"],
        "travel" => &["travel-17"],
        "retry" if retrying => &["travel-17"],
        "retry" => return Err(()),
        "slow" => &["supplies-09"],
        _ => &[],
    };
    Ok(ids
        .iter()
        .map(|&id| Row {
            id: id.into(),
            label: crate::request_title(id).expect("fixture record exists").into(),
        })
        .collect())
}

#[cfg(test)]
#[path = "index.tests.rs"]
mod tests;
