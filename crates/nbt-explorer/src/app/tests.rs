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

fn render_frame(
    app: &mut App,
    ctx: &egui::Context,
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let input = egui::RawInput {
        time: Some(time),
        events,
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest())
    });
    output.textures_delta.clear();
    output
}

fn text_position(frame: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    frame.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(text) if text.galley.text() == label => Some(text.pos),
        _ => None,
    })
}

#[test]
fn expander_click_and_keyboard_reversal_animate_the_subtree_in_place() {
    use nbt_model::format::{Tag, TagCompound};
    let ctx = egui::Context::default();
    let mut app = App::new(icons::Icons::load(&ctx), settings::Settings::default());
    let mut compound = TagCompound::new();
    for i in 0..4 {
        compound.add(format!("Child{i}"), Tag::Int(i));
    }
    let parent = app.store.add_root(NodeKind::Tag {
        tag: nbt_model::shared::tag_to_shared(&Tag::Compound(compound)),
    });
    app.store.add_root(NodeKind::Directory {
        path: "Tail".into(),
    });
    finish_jobs(&mut app, &ctx);
    let label = app.store.node_display(parent);
    let initial = render_frame(&mut app, &ctx, 1.0, vec![]);
    let parent_pos = text_position(&initial, &label).unwrap();
    let tail_y = text_position(&initial, "Tail").unwrap().y;
    let pos = parent_pos + egui::vec2(-30.0, 7.0);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    render_frame(
        &mut app,
        &ctx,
        1.01,
        vec![egui::Event::PointerMoved(pos), button(true)],
    );
    render_frame(&mut app, &ctx, 1.02, vec![button(false)]);
    finish_jobs(&mut app, &ctx);
    assert_eq!(app.primary, Some(parent));
    assert!(app.store.is_expanded(parent));
    let mid = render_frame(&mut app, &ctx, 1.11, vec![]);
    let mid_y = text_position(&mid, "Tail").unwrap().y;
    assert_eq!(text_position(&mid, &label), Some(parent_pos));
    assert!(mid_y > tail_y && mid_y < tail_y + 4.0 * (tail_y - parent_pos.y));
    assert!(text_position(&mid, "Child0: 0").is_some());
    assert!(text_position(&mid, "Child3: 3").is_none());

    let left = egui::Event::Key {
        key: Key::ArrowLeft,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let reversing = render_frame(&mut app, &ctx, 1.12, vec![left]);
    finish_jobs(&mut app, &ctx);
    assert!(!app.store.is_expanded(parent));
    let closing = render_frame(&mut app, &ctx, 1.12, vec![]);
    assert_eq!(
        text_position(&closing, "Tail"),
        text_position(&reversing, "Tail")
    );
    let later = render_frame(&mut app, &ctx, 1.15, vec![]);
    assert!(text_position(&later, "Tail").unwrap().y < text_position(&closing, "Tail").unwrap().y);
    assert!(text_position(&later, "Child0: 0").is_some());
    let closed = render_frame(&mut app, &ctx, 1.5, vec![]);
    assert_eq!(text_position(&closed, "Tail").unwrap().y, tail_y);
    assert!(text_position(&closed, "Child0: 0").is_none());
    assert!(app.tree_animation.is_none());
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
    assert_eq!(
        app.visible[10].text.render(crate::ui_text::renderer()),
        "Tag9: 0"
    );
    let old_rows = app.visible.as_ptr();
    let ui_thread = std::thread::current().id();
    let (release, wait) = std::sync::mpsc::channel();
    let first = app.visible[1].node;
    let idle_frame = render_frame(&mut app, &ctx, 1.0, vec![]);
    app.schedule(
        TextKey::UpdatingTree,
        move |store| {
            assert_ne!(std::thread::current().id(), ui_thread);
            wait.recv_timeout(std::time::Duration::from_secs(10))
                .unwrap();
            store.rename_tag(first, "Tag9999")
        },
        |_, renamed| assert!(renamed),
    );
    let busy = app.poll_jobs(&ctx);
    assert_eq!(busy, Some("Updating tree..."));
    for time in [1.01, 1.5] {
        let busy_frame = render_frame(&mut app, &ctx, time, vec![]);
        for label in ["File", "Tag0: 0"] {
            let idle_position = text_position(&idle_frame, label).unwrap();
            assert_eq!(text_position(&busy_frame, label), Some(idle_position));
        }
        if time < 1.25 {
            assert!(text_position(&busy_frame, "Updating tree...").is_none());
        }
    }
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

#[test]
fn settings_and_replace_actions_fit_at_both_scales() {
    use nbt_text::{I18n, Key as Label, Lang};
    for scale in [1.25, 1.5] {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        ctx.set_zoom_factor(scale);
        let settings = settings::Settings {
            ui_scale: scale,
            language: Lang::ZhCn,
            ..Default::default()
        };
        let mut app = App::new(icons::Icons::load(&ctx), settings);
        for (action, keys) in [
            (
                Action::Settings,
                &[
                    Label::Settings,
                    Label::Language,
                    Label::Scale,
                    Label::Ok,
                    Label::Cancel,
                ][..],
            ),
            (
                Action::Replace,
                &[Label::FindNext, Label::ReplaceAll, Label::Cancel][..],
            ),
        ] {
            app.dialog = None;
            // Replace opens on a selected tree node.
            let root = app.store.add_root(NodeKind::Directory {
                path: "世界".into(),
            });
            app.select_single(root);
            finish_jobs(&mut app, &ctx);
            app.handle(action, &ctx);
            let screen =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(774., 529.) / scale);
            let frame = || egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut draw = || {
                ctx.run_ui(frame(), |ui| {
                    eframe::App::ui(&mut app, ui, &mut eframe::Frame::_new_kittest())
                })
            };
            draw().textures_delta.clear();
            let mut output = draw();
            output.textures_delta.clear();
            for &key in keys {
                let label = I18n::new(Lang::ZhCn).text(key);
                assert!(
                    output.shapes.iter().any(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            let bounds = t.visual_bounding_rect();
                            screen.contains_rect(bounds) && s.clip_rect.contains_rect(bounds)
                        }
                        _ => false,
                    }),
                    "{label} is clipped at {scale}"
                );
            }
        }
    }
}
