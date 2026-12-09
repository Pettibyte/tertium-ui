//! Public sign-in fixture. It does not contact a real identity service.

use crate::{routes, verify_demo_code};
use tertium::{ActionContext, PageAccess, json};

struct SignIn;

#[derive(tertium::PageModel)]
struct Model {
    code: String,
    status: String,
}

#[tertium::page(access = PageAccess::Public, sign_in = true, model = Model)]
impl SignIn {
    async fn submit(ctx: ActionContext<Model>, code: String) {
        if verify_demo_code(&code).await {
            ctx.resume_after_sign_in(routes::Approvals);
        } else {
            ctx.patch("/status", json!("That code did not match. Try demo."));
        }
    }
}
