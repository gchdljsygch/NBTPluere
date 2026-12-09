use super::{App, Dialog};
use crate::dialogs::FindState;
use crate::replace_view::{ReplaceAction, ReplaceWindow};
use crate::ui_text::{renderer, TextKey};
use eframe::egui;
use nbt_model::{search, NodeId, NodeStore};

pub(super) struct SearchSession {
    root: NodeId,
    pub(super) results: Vec<Vec<String>>,
    index: usize,
}

impl SearchSession {
    fn next(&mut self, store: &mut NodeStore) -> Option<NodeId> {
        let path = self.results.get(self.index)?;
        self.index += 1;
        resolve_relative_path(store, self.root, path)
    }
}

enum ReplaceFindResult {
    Found(NodeId),
    End,
    None,
}

fn collect_matches(
    store: &mut NodeStore,
    root: NodeId,
    mut test: impl FnMut(&mut NodeStore, NodeId) -> bool,
) -> Vec<Vec<String>> {
    let mut results = Vec::new();
    let mut seen = std::collections::HashSet::new();
    search::walk(
        store,
        root,
        false,
        &mut test,
        &mut |store, id| {
            let path = relative_path_names(store, root, id);
            if seen.insert(path.clone()) {
                results.push(path);
            }
        },
        &mut |_, _| {},
    );
    results
}

fn ensure_rule_matches(store: &mut NodeStore, window: &mut ReplaceWindow) {
    if window.matches.is_some() {
        return;
    }
    window.matches = Some(
        window
            .search_root
            .map(|root| {
                collect_matches(store, root, |store, node| {
                    search::matches_rule(store, node, &window.rules, &mut Vec::new())
                })
            })
            .unwrap_or_default(),
    );
    window.match_index = 0;
    window.current = None;
}

fn replace_find_next_impl(store: &mut NodeStore, window: &mut ReplaceWindow) -> ReplaceFindResult {
    ensure_rule_matches(store, window);
    let Some(root) = window.search_root else {
        return ReplaceFindResult::None;
    };
    let Some(matches) = window.matches.as_ref() else {
        return ReplaceFindResult::None;
    };
    if window.match_index >= matches.len() {
        return ReplaceFindResult::End;
    }
    let path = matches[window.match_index].clone();
    window.match_index += 1;
    window.current = Some(path.clone());
    match resolve_relative_path(store, root, &path) {
        Some(node) => ReplaceFindResult::Found(node),
        None => ReplaceFindResult::None,
    }
}

fn replace_at(store: &mut NodeStore, window: &ReplaceWindow, node: NodeId) -> bool {
    if store.expand(node).is_err() {
        return false;
    }
    let mut matched = Vec::new();
    if !search::matches_rule(store, node, &window.rules, &mut matched) {
        return false;
    }
    let names: Vec<String> = window
        .replacements
        .iter()
        .map(|replacement| replacement.name.clone())
        .collect();
    for child in matched {
        let delete = window.delete_tags
            || store
                .node_name(child)
                .map(|name| names.contains(&name))
                .unwrap_or(false);
        if delete {
            store.delete_node(child);
        }
    }
    for replacement in &window.replacements {
        store.add_named_tag_copy(node, &replacement.name, &replacement.tag);
    }
    // Model add/delete operations already maintain the expanded child list.
    true
}

fn relative_path_names(store: &NodeStore, root: NodeId, node: NodeId) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = node;
    while current != root {
        names.push(store.node_path_name(current));
        match store.parent(current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    names.reverse();
    names
}

pub(super) fn resolve_relative_path(
    store: &mut NodeStore,
    root: NodeId,
    names: &[String],
) -> Option<NodeId> {
    if !store.is_alive(root) {
        return None;
    }
    let mut current = root;
    for name in names {
        store.expand(current).ok()?;
        current = if store.is_ordered_container(current) {
            *store.children(current).get(name.parse::<usize>().ok()?)?
        } else {
            store
                .children(current)
                .iter()
                .copied()
                .find(|&child| store.node_path_name(child) == *name)?
        };
    }
    Some(current)
}

impl App {
    pub(super) fn begin_find(&mut self) {
        let Some(node) = self.primary else {
            return;
        };
        if !self.store.can_search_node(node) {
            return;
        }
        self.dialog = Some(Dialog::Find(FindState {
            name: String::new(),
            value: String::new(),
            check_name: false,
            check_value: false,
            root: node,
        }));
    }

    pub(super) fn start_search(
        &mut self,
        root: NodeId,
        name: Option<String>,
        value: Option<String>,
    ) {
        self.search_session = None;
        let i18n = renderer();
        self.schedule(
            TextKey::Searching,
            move |store| {
                let mut session = SearchSession {
                    root,
                    results: collect_matches(store, root, |store, node| {
                        search::matches_name_value_in(
                            store,
                            node,
                            name.as_deref(),
                            value.as_deref(),
                            i18n,
                        )
                    }),
                    index: 0,
                };
                let node = session.next(store);
                (session, node)
            },
            |app, (session, node)| app.finish_search(session, node),
        );
    }

    fn finish_search(&mut self, session: SearchSession, node: Option<NodeId>) {
        if session.results.is_empty() {
            self.show_message(TextKey::EndOfResults);
        } else {
            self.search_session = Some(session);
        }
        if let Some(node) = node {
            self.select_single(node);
            self.scroll_to = Some(node);
        }
    }

    pub(super) fn find_next(&mut self) {
        if let Some(mut session) = self.search_session.take() {
            if session.index >= session.results.len() {
                self.show_message(TextKey::EndOfResults);
                return;
            }
            self.schedule(
                TextKey::FindingNextResult,
                move |store| {
                    let node = session.next(store);
                    (session, node)
                },
                |app, (session, node)| app.finish_search(session, node),
            );
        } else {
            self.begin_find();
        }
    }

    pub(super) fn draw_replace_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.replace_window.take() else {
            return;
        };
        let action = window.show(ctx, &self.store);
        self.handle_replace(window, action);
    }

    pub(super) fn handle_replace(&mut self, mut window: ReplaceWindow, action: ReplaceAction) {
        match action {
            ReplaceAction::None => self.replace_window = Some(window),
            ReplaceAction::Cancel => {}
            action => self.schedule(
                TextKey::FindingAndReplacing,
                move |store| {
                    let mut found = None;
                    let mut end = false;
                    match action {
                        ReplaceAction::FindNext => match replace_find_next_impl(store, &mut window)
                        {
                            ReplaceFindResult::Found(node) => {
                                let _ = store.expand(node);
                                found = Some(node);
                            }
                            ReplaceFindResult::End => end = true,
                            ReplaceFindResult::None => {}
                        },
                        ReplaceAction::Replace => {
                            if let (Some(root), Some(path)) = (window.search_root, &window.current)
                            {
                                if let Some(node) = resolve_relative_path(store, root, path) {
                                    replace_at(store, &window, node);
                                }
                            }
                        }
                        ReplaceAction::ReplaceAll => {
                            ensure_rule_matches(store, &mut window);
                            if let Some(root) = window.search_root {
                                for path in window.matches.take().unwrap_or_default() {
                                    if let Some(node) = resolve_relative_path(store, root, &path) {
                                        replace_at(store, &window, node);
                                    }
                                }
                            }
                            window.reset_search();
                            end = true;
                        }
                        _ => unreachable!(),
                    }
                    (window, found, end)
                },
                |app, (window, found, end)| {
                    app.replace_window = Some(window);
                    if let Some(node) = found {
                        app.select_single(node);
                        app.scroll_to = Some(node);
                    }
                    if end {
                        app.show_message(TextKey::EndOfReplaceResults);
                    }
                },
            ),
        }
    }
}
