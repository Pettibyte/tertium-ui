//! Protected detail for one sample approval. Only allowed routes run `load`.

use crate::{request_title, routes, signed_in};
use tertium::{AccessDecision, ActionContext, PageAccess, json};

struct ApprovalDetail;

#[derive(tertium::PageModel)]
struct Model {
    request_id: String,
    title: String,
}

#[tertium::page(access = PageAccess::Authenticated, route = routes::ApprovalsDetail, model = Model)]
impl ApprovalDetail {
    fn access(route: routes::ApprovalsDetail) -> AccessDecision {
        if !signed_in() {
            return AccessDecision::SignInRequired;
        }
        match request_title(route.request_id.as_str()) {
            Some(_) => AccessDecision::Allow,
            None => AccessDecision::Forbidden,
        }
    }

    async fn load(ctx: ActionContext<Model>, route: routes::ApprovalsDetail) {
        let id = route.request_id.as_str();
        ctx.update(vec![
            ("/request_id".into(), json!(format!("Request ID: {id}"))),
            ("/title".into(), json!(request_title(id))),
        ]);
    }
}
