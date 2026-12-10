//! Full holding record addressed by the generated typed route.

use crate::{
    locale::Locale,
    portfolio::{HOLDINGS, units_label, value_label},
    routes,
};
use tertium::{ActionContext, PageAccess, json};

#[derive(tertium::PageModel)]
#[allow(non_snake_case)] // The Web host reads this committed model path for pronunciation.
struct Model {
    languageTag: String,
    title: String,
    id: String,
    units: String,
    value: String,
    back: String,
}

struct HoldingDetail;

#[tertium::page(access = PageAccess::Public, route = routes::HoldingsDetail, model = Model)]
impl HoldingDetail {
    async fn load(ctx: ActionContext<Model>, route: routes::HoldingsDetail) {
        let locale = Locale::active();
        let mut updates = vec![
            ("/languageTag".into(), json!(locale.tag())),
            (
                "/back".into(),
                json!(locale.text("Back to portfolio", "Zurück zur Depotübersicht")),
            ),
        ];
        let Some(holding) = HOLDINGS
            .iter()
            .find(|holding| holding.id == route.holding_id.as_str())
        else {
            updates.push((
                "/title".into(),
                json!(locale.text("Holding not found.", "Position nicht gefunden.")),
            ));
            ctx.update(updates);
            return;
        };
        updates.extend([
            ("/title".into(), json!(holding.name)),
            (
                "/id".into(),
                json!(format!(
                    "{}: {}",
                    locale.text("Holding ID", "Positions-ID"),
                    holding.id
                )),
            ),
            (
                "/units".into(),
                json!(format!(
                    "{}: {}",
                    units_label(locale),
                    locale.number(holding.units)
                )),
            ),
            (
                "/value".into(),
                json!(format!(
                    "{}: {}",
                    value_label(locale),
                    locale.usd(holding.cents)
                )),
            ),
        ]);
        ctx.update(updates);
    }

    async fn back(ctx: ActionContext<Model>) {
        ctx.navigate(routes::Index);
    }
}
