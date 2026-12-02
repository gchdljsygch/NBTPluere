use super::search::resolve_relative_path;
use super::*;
use crate::replace_view::{self, ReplaceAction};
use eframe::egui::Key;
use nbt_model::{search as model_search, shared::TagValue, NodeKind, TagType};
use std::{path::Path, sync::Arc};

fn finish_jobs(app: &mut App, ctx: &egui::Context) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.poll_jobs(ctx).is_some() {
        assert!(
            std::time::Instant::now() < deadline,
            "background work timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn busy_tree_can_render_while_worker_exclusively_owns_document() {
    let ctx = egui::Context::default();
    let mut app = App::new(icons::Icons::load(&ctx), settings::Settings::default());
    let root = app.store.add_root(NodeKind::Tag {
        tag: nbt_model::shared::new_compound_shared(),
    });
    app.store.expand(root).unwrap();
    for index in (0..4096).rev() {
        app.store
            .create_tag(root, TagType::Int, Some(&format!("Tag{index}")))
            .unwrap();
    }
    finish_jobs(&mut app, &ctx);
    assert_eq!(app.visible[10].display, "Tag9: 0");
    let old_rows = app.visible.as_ptr();
    let ui_thread = std::thread::current().id();
    let (release, wait) = std::sync::mpsc::channel();
    let first = app.visible[1].node;
    app.schedule(
        "Renaming...",
        move |store| {
            assert_ne!(std::thread::current().id(), ui_thread);
            wait.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            store.rename_tag(first, "Tag9999")
        },
        |_, renamed| assert!(renamed),
    );
    let busy = app.poll_jobs(&ctx);
    assert_eq!(busy, Some("Renaming..."));
    ctx.run_ui(egui::RawInput::default(), |ui| app.draw_tree(ui, busy))
        .textures_delta
        .clear();
    assert_eq!(old_rows, app.visible.as_ptr());
    release.send(()).unwrap();
    finish_jobs(&mut app, &ctx);
    assert_eq!(app.visible.last().unwrap().node, first);
    let rows = app.visible.as_ptr();
    for _ in 0..3 {
        assert!(app.poll_jobs(&ctx).is_none());
        ctx.run_ui(egui::RawInput::default(), |ui| app.draw_tree(ui, None))
            .textures_delta
            .clear();
        assert_eq!(rows, app.visible.as_ptr());
    }
}

#[test]
fn background_find_and_replace_see_unsaved_and_collapsed_tags() {
    use nbt_model::format::{Tag, TagCompound};
    let ctx = egui::Context::default();
    let mut app = App::new(icons::Icons::load(&ctx), settings::Settings::default());
    let mut entries = TagCompound::new();
    for (key, value) in [("One", 1), ("Two", 2)] {
        let mut child = TagCompound::new();
        child.add("Count", Tag::Int(value));
        entries.add(key, Tag::Compound(child));
    }
    let root = app.store.add_root(NodeKind::Tag {
        tag: nbt_model::shared::tag_to_shared(&Tag::Compound(entries)),
    });
    let count =
        resolve_relative_path(&mut app.store, root, &["One".into(), "Count".into()]).unwrap();
    app.store.set_tag_value(count, TagValue::Int(2));
    app.start_search(root, Some("Count".into()), Some("2".into()));
    finish_jobs(&mut app, &ctx);
    assert_eq!(app.primary, Some(count));
    assert_eq!(app.search_session.as_ref().unwrap().results.len(), 2);
    let mut window = ReplaceWindow::new(Some(root));
    window.rules = model_search::Rule::integral(
        TagType::Int,
        "Count",
        model_search::NumericOperator::Equals,
        2,
    );
    window.replacements.push(replace_view::ReplacementTag {
        name: "Count".into(),
        tag: nbt_model::shared::tag_to_shared(&Tag::Int(3)),
    });
    app.handle_replace(window, ReplaceAction::ReplaceAll);
    finish_jobs(&mut app, &ctx);
    for key in ["One", "Two"] {
        let node =
            resolve_relative_path(&mut app.store, root, &[key.into(), "Count".into()]).unwrap();
        assert_eq!(app.store.node_display(node), "Count: 3");
    }
    assert!(app.store.has_modifications());
}

#[derive(Debug)]
struct DroppedPath(&'static str);

impl egui::DroppedFile for DroppedPath {
    fn path(&self) -> &Path {
        Path::new(self.0)
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        unreachable!("opening uses the file path")
    }
}

#[test]
fn recent_and_dropped_paths_wait_for_confirmation_and_cancel_keeps_edits() {
    let ctx = egui::Context::default();
    let mut app = App::new(icons::Icons::load(&ctx), settings::Settings::default());
    let root = app.store.add_root(NodeKind::Directory {
        path: "current".into(),
    });
    app.store.set_data_modified(root, true);
    app.primary = Some(root);

    for dropped in [false, true] {
        let mut input = egui::RawInput::default();
        let mut paths = vec!["next.dat".to_owned()];
        if dropped {
            paths.push("another.dat".to_owned());
            input.dropped_files = vec![
                Arc::new(DroppedPath("next.dat")),
                Arc::new(DroppedPath("another.dat")),
            ];
        }
        ctx.run_ui(input, |_| {
            if dropped {
                app.handle_dropped_files(&ctx);
            } else {
                app.handle(Action::OpenPath(paths.clone()), &ctx);
            }
        })
        .textures_delta
        .clear();
        assert!(app.message.as_ref().unwrap().ok_cancel);
        assert!(matches!(&app.message_ok, Some(Pending::OpenPaths(pending)) if *pending == paths));

        let escape = egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let input = egui::RawInput {
            events: vec![escape],
            ..Default::default()
        };
        ctx.run_ui(input, |_| app.draw_dialogs(&ctx))
            .textures_delta
            .clear();
        assert!(app.message.is_none() && app.message_ok.is_none());
        assert_eq!(app.store.roots(), &[root]);
        assert_eq!(app.primary, Some(root));
        assert!(app.store.has_modifications());
    }
}
