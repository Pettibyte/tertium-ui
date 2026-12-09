//! Public landing page. The drawer and this page both open the shared list.

use crate::routes;
use tertium::{ActionContext, PageAccess};

struct Home;

#[derive(tertium::PageModel)]
struct Model {}

#[tertium::page(access = PageAccess::Public, model = Model)]
impl Home {
    async fn open_list(ctx: ActionContext<Model>) {
        ctx.navigate(routes::Approvals);
    }
}
