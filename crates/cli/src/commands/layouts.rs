use frameharbor_core::{LayoutCheck, LayoutList, check_layout, list_layouts};

use crate::output::Output;
use crate::text::{Colour, Style, Table};

pub fn run(output: Output, template: Option<&str>) {
    if let Some(template) = template {
        let check = check_layout(template);
        output.document(&check, |style| check_text(&check, style));
    } else {
        let list = list_layouts();
        output.document(&list, |style| list_text(&list, style));
    }
}

fn check_text(check: &LayoutCheck, style: Style) -> String {
    match (&check.example, &check.error) {
        (Some(example), _) => format!("{}  {example}\n", style.paint(Colour::Green, "valid")),
        (None, Some(error)) => format!("{}  {error}\n", style.paint(Colour::Red, "invalid")),
        (None, None) => String::new(),
    }
}

fn list_text(list: &LayoutList, style: Style) -> String {
    let mut layouts = Table::new(&[]);
    layouts.header(style, ["LAYOUT", "TEMPLATE", "EXAMPLE"]);
    for layout in &list.layouts {
        layouts.row([
            layout.id.clone(),
            layout.template.clone(),
            layout.example.clone(),
        ]);
    }
    let mut tokens = Table::new(&[]);
    tokens.header(style, ["TOKEN", "MEANING"]);
    for token in &list.tokens {
        tokens.row([token.token.clone(), token.description.clone()]);
    }
    format!("{}\n{}", layouts.render(), tokens.render())
}
