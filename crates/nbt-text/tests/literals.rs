//! Check user-visible sinks in production Rust, including multiline calls.
//! IDs, shortcut syntax, data formats, and text in unit tests are independent
//! of the language catalog.
use std::{fs, path::Path};
use syn::{
    punctuated::Punctuated,
    visit::{self, Visit},
    Expr, ItemMod, Lit, Macro, Token,
};

#[derive(Default)]
struct Lint {
    violations: Vec<String>,
}

fn has_words(text: &str) -> bool {
    // Rust format slots may contain identifiers, types and format specifiers.
    let mut slot = false;
    text.strip_prefix("0x")
        .unwrap_or(text)
        .chars()
        .any(|ch| match ch {
            '{' => {
                slot = true;
                false
            }
            '}' => {
                slot = false;
                false
            }
            _ => !slot && ch.is_alphabetic(),
        })
}

impl Lint {
    fn check(&mut self, expression: &Expr) {
        match expression {
            Expr::Lit(lit) => {
                if let Lit::Str(s) = &lit.lit {
                    if has_words(&s.value()) {
                        self.violations.push(s.value());
                    }
                }
            }
            Expr::Reference(r) => self.check(&r.expr),
            Expr::Paren(p) => self.check(&p.expr),
            Expr::Macro(m) if m.mac.path.is_ident("format") || m.mac.path.is_ident("concat") => {
                self.arguments(&m.mac)
            }
            Expr::MethodCall(m) => self.check(&m.receiver),
            _ => {}
        }
    }
    fn arguments(&mut self, mac: &Macro) {
        let args = mac
            .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
            .unwrap();
        for arg in args {
            self.check(&arg);
        }
    }
}
impl<'ast> Visit<'ast> for Lint {
    fn visit_type_path(&mut self, ty: &'ast syn::TypePath) {
        if let Some(segment) = ty.path.segments.last() {
            if segment.ident == "Result" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(syn::Type::Path(error))) =
                        args.args.iter().nth(1)
                    {
                        if error
                            .path
                            .segments
                            .last()
                            .is_some_and(|s| s.ident == "String")
                        {
                            self.violations.push("Result with a String error".into());
                        }
                    }
                }
            }
        }
        visit::visit_type_path(self, ty);
    }
    fn visit_item_mod(&mut self, m: &'ast ItemMod) {
        if !m.attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr.parse_args::<syn::Ident>().is_ok_and(|v| v == "test")
        }) {
            visit::visit_item_mod(self, m);
        }
    }
    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        let index = match m.method.to_string().as_str() {
            "button" | "label" | "heading" | "menu_button" | "on_hover_text" | "hint_text"
            | "selected_text" | "monospace" | "set_description" | "set_title" | "add_filter" => {
                Some(0)
            }
            "colored_label" | "selectable_label" | "checkbox" => Some(1),
            "selectable_value" => Some(2),
            _ => None,
        };
        if let Some(arg) = index.and_then(|i| m.args.iter().nth(i)) {
            self.check(arg);
        }
        visit::visit_expr_method_call(self, m);
    }
    fn visit_expr_call(&mut self, c: &'ast syn::ExprCall) {
        if let Expr::Path(p) = c.func.as_ref() {
            let parts: Vec<_> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if parts.last().is_some_and(|n| n == "out_line" || n == "Err")
                || (parts.last().is_some_and(|n| n == "new")
                    && parts
                        .iter()
                        .any(|n| matches!(n.as_str(), "Button" | "Label" | "Window" | "RichText")))
            {
                if let Some(arg) = c.args.first() {
                    self.check(arg);
                }
            }
        }
        visit::visit_expr_call(self, c);
    }
    fn visit_macro(&mut self, m: &'ast Macro) {
        if ["println", "eprintln", "print", "eprint"]
            .iter()
            .any(|name| m.path.is_ident(name))
        {
            self.arguments(m);
        }
    }
}
fn lint_directory(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            lint_directory(&path);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs")
            || path.file_name().unwrap() == "tests.rs"
        {
            continue;
        }
        let file = syn::parse_file(&fs::read_to_string(&path).unwrap()).unwrap();
        let mut lint = Lint::default();
        lint.visit_file(&file);
        assert!(
            lint.violations.is_empty(),
            "{} contains untranslated text: {:?}",
            path.display(),
            lint.violations
        );
    }
}
#[test]
fn application_messages_use_catalogs() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for name in ["nbt-explorer", "nbt-util", "nbt-model", "nbt-format"] {
        lint_directory(&crates.join(name).join("src"));
    }
}
#[test]
fn detects_direct_and_formatted_literals() {
    let file = syn::parse_quote! {
        fn draw() {
            ui.button("Save");
            ui.colored_label(red, format!("Failed: {}", path));
            eprintln!("{error}");
            ui.label(">");
        }
        type WorkerResult = Result<(), String>;
    };
    let mut lint = Lint::default();
    lint.visit_file(&file);
    assert_eq!(
        lint.violations,
        ["Save", "Failed: {}", "Result with a String error"]
    );
}
