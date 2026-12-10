//! Main portfolio page. Draft fields stay in the host until an action reads them.

use crate::{
    locale::Locale,
    portfolio::{self, Grid, HOLDINGS, Performance, Range},
    routes,
};
use tertium::{ActionContext, PageAccess, Updates, json};

#[derive(tertium::PageModel, tertium::serde::Serialize)]
#[serde(crate = "tertium::serde")]
struct Labels {
    title: String,
    language: String,
    apply_language: String,
    performance: String,
    january: String,
    late: String,
    february: String,
    form: String,
    note: String,
    validate: String,
    open: String,
    remove: String,
}

fn labels(locale: Locale) -> Labels {
    let tr = |en, de| locale.text(en, de).into();
    Labels {
        title: tr("Portfolio", "Depotübersicht"),
        language: tr("Language", "Sprache"),
        apply_language: tr("Apply language", "Sprache übernehmen"),
        performance: tr("Portfolio performance", "Wertentwicklung des Depots"),
        january: tr("January 2025", "Januar 2025"),
        late: tr("January 12–31, 2025", "12.–31. Januar 2025"),
        february: tr("February 2025", "Februar 2025"),
        form: tr("Review note", "Prüfvermerk"),
        note: tr(
            "Note for your next portfolio review",
            "Anmerkung für Ihre nächste Überprüfung des Wertpapierdepots",
        ),
        validate: tr("Check note", "Anmerkung prüfen"),
        open: tr("Open holding", "Position öffnen"),
        remove: tr("Remove holding", "Position aus der Liste entfernen"),
    }
}

#[derive(Clone, Copy)]
enum Validation {
    Unchecked,
    TooShort,
    Accepted,
}

impl Validation {
    fn from_code(code: &str) -> Self {
        match code {
            "too_short" => Self::TooShort,
            "accepted" => Self::Accepted,
            _ => Self::Unchecked,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Unchecked => "",
            Self::TooShort => "too_short",
            Self::Accepted => "accepted",
        }
    }

    fn message(self, locale: Locale) -> &'static str {
        match self {
            Self::Unchecked => "",
            Self::TooShort => locale.text(
                "Enter at least six characters.",
                "Geben Sie mindestens sechs Zeichen ein.",
            ),
            Self::Accepted => locale.text(
                "Note is ready for review.",
                "Die Anmerkung ist zur Überprüfung bereit.",
            ),
        }
    }
}

#[derive(tertium::PageModel, tertium::serde::Serialize)]
#[serde(crate = "tertium::serde")]
#[allow(non_snake_case)] // The Web host reads this committed model path for pronunciation.
struct Model {
    languageTag: String,
    language: Vec<String>,
    labels: Labels,
    grid: Grid,
    hidden: Vec<String>,
    range: String,
    performance: Performance,
    note: String,
    validation_code: String,
    validation_message: String,
}

impl Default for Model {
    fn default() -> Self {
        let locale = Locale::active();
        let range = Range::January;
        Self {
            languageTag: locale.tag().into(),
            language: vec![locale.tag().into()],
            labels: labels(locale),
            grid: portfolio::grid(locale, &[]),
            hidden: Vec::new(),
            range: range.id().into(),
            performance: portfolio::performance(locale, range),
            note: String::new(),
            validation_code: String::new(),
            validation_message: String::new(),
        }
    }
}

struct Portfolio;

#[tertium::page(access = PageAccess::Public, model = Model, seed = rust)]
impl Portfolio {
    async fn open_holding(ctx: ActionContext<Model>, row_id: String) {
        if !HOLDINGS.iter().any(|holding| holding.id == row_id) {
            return;
        }
        if let Ok(holding_id) = routes::HoldingsDetailHoldingId::try_from(row_id) {
            ctx.navigate(routes::HoldingsDetail { holding_id });
        }
    }

    async fn remove_holding(ctx: ActionContext<Model>, row_id: String) {
        let mut hidden = hidden_rows(&ctx);
        if hidden.contains(&row_id) || !HOLDINGS.iter().any(|holding| holding.id == row_id) {
            return;
        }
        hidden.push(row_id);
        ctx.update(vec![
            (
                "/grid".into(),
                json!(portfolio::grid(Locale::active(), &hidden)),
            ),
            ("/hidden".into(), json!(hidden)),
        ]);
    }

    async fn january(ctx: ActionContext<Model>) {
        ctx.update(range_updates(Locale::active(), Range::January));
    }

    async fn late_january(ctx: ActionContext<Model>) {
        ctx.update(range_updates(Locale::active(), Range::JanuaryLate));
    }

    async fn february(ctx: ActionContext<Model>) {
        ctx.update(range_updates(Locale::active(), Range::February));
    }

    async fn validate(ctx: ActionContext<Model>, note: String) {
        let validation = if note.trim().chars().take(6).count() == 6 {
            Validation::Accepted
        } else {
            Validation::TooShort
        };
        ctx.update(vec![
            ("/validation_code".into(), json!(validation.code())),
            (
                "/validation_message".into(),
                json!(validation.message(Locale::active())),
            ),
        ]);
    }

    async fn apply_language(ctx: ActionContext<Model>, language: Vec<String>) {
        let locale = Locale::from_tag(language.first().map_or("", String::as_str));
        let range = Range::from_id(&read_string(&ctx, "/range"));
        let validation = Validation::from_code(&read_string(&ctx, "/validation_code"));
        locale.activate();
        // Reformat committed views and the current error. Never patch a draft here.
        let mut updates = range_updates(locale, range);
        updates.extend([
            ("/languageTag".into(), json!(locale.tag())),
            ("/labels".into(), json!(labels(locale))),
            (
                "/grid".into(),
                json!(portfolio::grid(locale, &hidden_rows(&ctx))),
            ),
            (
                "/validation_message".into(),
                json!(validation.message(locale)),
            ),
        ]);
        ctx.update(updates);
    }
}

fn range_updates(locale: Locale, range: Range) -> Updates {
    vec![
        ("/range".into(), json!(range.id())),
        (
            "/performance".into(),
            json!(portfolio::performance(locale, range)),
        ),
    ]
}

fn read_string(ctx: &ActionContext<Model>, path: &str) -> String {
    ctx.read(path)
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn hidden_rows(ctx: &ActionContext<Model>) -> Vec<String> {
    ctx.read("/hidden")
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "index.tests.rs"]
mod tests;
