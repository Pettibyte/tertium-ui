use tertium::{PageAccess, Updates, json};

#[derive(tertium::PageModel)]
struct Form {
    reference: String,
    status: String,
}

struct ValidationForm;

#[tertium::page(access = PageAccess::Public, model = Form)]
impl ValidationForm {
    fn check_reference(reference: String) -> Updates {
        let message = if reference.trim().chars().count() < 3 {
            "Enter at least three characters."
        } else {
            "Code accepted."
        };
        vec![("/status".into(), json!(message))]
    }
}
