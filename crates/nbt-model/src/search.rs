//! Search rules (`NBTModel/Search/SearchRule.cs`) and the search walker
//! (`NBTExplorer/SearchWorker.cs`).
//!
//! A rule only matches compound tag nodes.  Rules look up named children in the
//! compound's tag map and, when they match, add the *visible child node* to the
//! match list (the replace feature uses that list to delete the old tags).

use nbt_format::numfmt::{parse_f64, parse_i64};
use nbt_format::TagType;
use nbt_text::{I18n, Key};

use crate::shared::{tag_type, SharedTag, TagValue};
use crate::store::{NodeId, NodeStore};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NumericOperator {
    Equals,
    NotEquals,
    GreaterThan,
    LessThan,
    Any,
}

impl NumericOperator {
    pub fn as_str(self) -> &'static str {
        self.label(I18n::default())
    }

    fn label(self, i18n: I18n) -> &'static str {
        match self {
            NumericOperator::Equals => "=",
            NumericOperator::NotEquals => "!=",
            NumericOperator::GreaterThan => ">",
            NumericOperator::LessThan => "<",
            NumericOperator::Any => i18n.text(Key::OperatorAny),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StringOperator {
    Equals,
    NotEquals,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    Any,
}

impl StringOperator {
    pub fn as_str(self) -> &'static str {
        self.label(I18n::default())
    }

    fn label(self, i18n: I18n) -> &'static str {
        match self {
            StringOperator::Equals => "=",
            StringOperator::NotEquals => "!=",
            StringOperator::Contains => i18n.text(Key::Contains),
            StringOperator::NotContains => i18n.text(Key::OperatorNotContains),
            StringOperator::StartsWith => i18n.text(Key::OperatorStartsWith),
            StringOperator::EndsWith => i18n.text(Key::OperatorEndsWith),
            StringOperator::Any => i18n.text(Key::OperatorAny),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WildcardOperator {
    Equals,
    NotEquals,
    Any,
}

impl WildcardOperator {
    pub fn as_str(self) -> &'static str {
        self.label(I18n::default())
    }

    fn label(self, i18n: I18n) -> &'static str {
        match self {
            WildcardOperator::Equals => "=",
            WildcardOperator::NotEquals => "!=",
            WildcardOperator::Any => i18n.text(Key::OperatorAny),
        }
    }
}

#[derive(Clone, Debug)]
pub struct IntegralRule {
    pub numeric_tag_type: TagType,
    pub name: String,
    pub value: i64,
    pub operator: NumericOperator,
}

#[derive(Clone, Debug)]
pub struct FloatRule {
    pub numeric_tag_type: TagType,
    pub name: String,
    pub value: f64,
    pub operator: NumericOperator,
}

#[derive(Clone, Debug)]
pub struct StringRule {
    pub name: String,
    pub value: String,
    pub operator: StringOperator,
}

#[derive(Clone, Debug)]
pub struct WildcardRule {
    pub name: String,
    pub value: String,
    pub operator: WildcardOperator,
}

#[derive(Clone, Debug)]
pub struct GroupRule {
    pub rules: Vec<Rule>,
}

impl GroupRule {
    pub fn new() -> GroupRule {
        GroupRule { rules: Vec::new() }
    }
}

impl Default for GroupRule {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub enum Rule {
    Union(GroupRule),
    Intersect(GroupRule),
    Root(GroupRule),
    Byte(IntegralRule),
    Short(IntegralRule),
    Int(IntegralRule),
    Long(IntegralRule),
    Float(FloatRule),
    Double(FloatRule),
    String(StringRule),
    Wildcard(WildcardRule),
}

impl Rule {
    pub fn integral(
        tag_type: TagType,
        name: impl Into<String>,
        operator: NumericOperator,
        value: i64,
    ) -> Rule {
        let rule = IntegralRule {
            numeric_tag_type: tag_type,
            name: name.into(),
            value,
            operator,
        };
        match tag_type {
            TagType::Byte => Rule::Byte(rule),
            TagType::Short => Rule::Short(rule),
            TagType::Int => Rule::Int(rule),
            _ => Rule::Long(rule),
        }
    }

    pub fn float(
        tag_type: TagType,
        name: impl Into<String>,
        operator: NumericOperator,
        value: f64,
    ) -> Rule {
        let rule = FloatRule {
            numeric_tag_type: tag_type,
            name: name.into(),
            value,
            operator,
        };
        match tag_type {
            TagType::Float => Rule::Float(rule),
            _ => Rule::Double(rule),
        }
    }

    /// `SearchRule.NodeDisplay`
    pub fn node_display(&self) -> String {
        self.display_in(I18n::default())
    }

    pub fn display_in(&self, i18n: I18n) -> String {
        let (name, operator, value) = match self {
            Rule::Union(_) => return i18n.text(Key::MatchAny).to_owned(),
            Rule::Intersect(_) => return i18n.text(Key::MatchAll).to_owned(),
            Rule::Root(_) => return i18n.text(Key::SearchRules).to_owned(),
            Rule::Byte(rule) | Rule::Short(rule) | Rule::Int(rule) | Rule::Long(rule) => (
                &rule.name,
                rule.operator.label(i18n),
                (rule.operator != NumericOperator::Any).then(|| rule.value.to_string()),
            ),
            Rule::Float(rule) | Rule::Double(rule) => (
                &rule.name,
                rule.operator.label(i18n),
                (rule.operator != NumericOperator::Any)
                    .then(|| nbt_format::numfmt::format_g_f64(rule.value)),
            ),
            Rule::String(rule) => (
                &rule.name,
                rule.operator.label(i18n),
                (rule.operator != StringOperator::Any)
                    .then(|| i18n.format(Key::QuotedValue, &[&rule.value])),
            ),
            Rule::Wildcard(rule) => (
                &rule.name,
                rule.operator.label(i18n),
                (rule.operator != WildcardOperator::Any).then(|| rule.value.clone()),
            ),
        };
        i18n.format(
            Key::RuleExpression,
            &[name, &operator, &value.as_deref().unwrap_or_default()],
        )
    }

    pub fn is_group(&self) -> bool {
        matches!(self, Rule::Union(_) | Rule::Intersect(_) | Rule::Root(_))
    }

    pub fn group(&self) -> Option<&GroupRule> {
        match self {
            Rule::Union(group) | Rule::Intersect(group) | Rule::Root(group) => Some(group),
            _ => None,
        }
    }

    pub fn group_mut(&mut self) -> Option<&mut GroupRule> {
        match self {
            Rule::Union(group) | Rule::Intersect(group) | Rule::Root(group) => Some(group),
            _ => None,
        }
    }

    /// `SearchRule.Matches(container, matchedNodes)`
    pub fn matches(&self, store: &NodeStore, container: NodeId, matched: &mut Vec<NodeId>) -> bool {
        match self {
            Rule::Union(group) => group
                .rules
                .iter()
                .any(|rule| rule.matches(store, container, matched)),
            Rule::Intersect(group) | Rule::Root(group) => group
                .rules
                .iter()
                .all(|rule| rule.matches(store, container, matched)),
            Rule::Byte(rule) => integral_matches(store, container, matched, rule, TagType::Byte),
            Rule::Short(rule) => integral_matches(store, container, matched, rule, TagType::Short),
            Rule::Int(rule) => integral_matches(store, container, matched, rule, TagType::Int),
            Rule::Long(rule) => integral_matches(store, container, matched, rule, TagType::Long),
            Rule::Float(rule) => float_matches(store, container, matched, rule, TagType::Float),
            Rule::Double(rule) => float_matches(store, container, matched, rule, TagType::Double),
            Rule::String(rule) => string_matches(store, container, matched, rule),
            Rule::Wildcard(rule) => wildcard_matches(store, container, matched, rule),
        }
    }
}

fn get_child(store: &NodeStore, container: NodeId, name: &str) -> Option<NodeId> {
    store
        .children(container)
        .iter()
        .find(|&&child| store.node_name(child).as_deref() == Some(name))
        .copied()
}

fn lookup_tag(store: &NodeStore, container: NodeId, name: &str) -> Option<SharedTag> {
    let compound = store.compound_tag(container)?;
    let TagValue::Compound(map) = &*compound.borrow() else {
        return None;
    };
    map.get(name)
}

fn integral_matches(
    store: &NodeStore,
    container: NodeId,
    matched: &mut Vec<NodeId>,
    rule: &IntegralRule,
    expected_type: TagType,
) -> bool {
    let child = get_child(store, container, &rule.name);
    let Some(tag) = lookup_tag(store, container, &rule.name) else {
        return false;
    };
    if tag_type(&tag) != expected_type {
        return false;
    }
    let value = match &*tag.borrow() {
        TagValue::Byte(v) => *v as i64,
        TagValue::Short(v) => *v as i64,
        TagValue::Int(v) => *v as i64,
        TagValue::Long(v) => *v,
        _ => return false,
    };
    let matches = match rule.operator {
        NumericOperator::Equals => value == rule.value,
        NumericOperator::NotEquals => value != rule.value,
        NumericOperator::GreaterThan => value > rule.value,
        NumericOperator::LessThan => value < rule.value,
        NumericOperator::Any => true,
    };
    if !matches {
        return false;
    }
    if let Some(child) = child {
        if !matched.contains(&child) {
            matched.push(child);
        }
    }
    true
}

fn float_matches(
    store: &NodeStore,
    container: NodeId,
    matched: &mut Vec<NodeId>,
    rule: &FloatRule,
    expected_type: TagType,
) -> bool {
    let child = get_child(store, container, &rule.name);
    let Some(tag) = lookup_tag(store, container, &rule.name) else {
        return false;
    };
    if tag_type(&tag) != expected_type {
        return false;
    }
    let value = match &*tag.borrow() {
        TagValue::Float(v) => *v as f64,
        TagValue::Double(v) => *v,
        _ => return false,
    };
    let matches = match rule.operator {
        NumericOperator::Equals => value == rule.value,
        NumericOperator::NotEquals => value != rule.value,
        NumericOperator::GreaterThan => value > rule.value,
        NumericOperator::LessThan => value < rule.value,
        NumericOperator::Any => true,
    };
    if !matches {
        return false;
    }
    if let Some(child) = child {
        if !matched.contains(&child) {
            matched.push(child);
        }
    }
    true
}

fn string_matches(
    store: &NodeStore,
    container: NodeId,
    matched: &mut Vec<NodeId>,
    rule: &StringRule,
) -> bool {
    let child = get_child(store, container, &rule.name);
    let Some(tag) = lookup_tag(store, container, &rule.name) else {
        return false;
    };
    let TagValue::String(value) = &*tag.borrow() else {
        return false;
    };
    let matches = match rule.operator {
        StringOperator::Equals => *value == rule.value,
        StringOperator::NotEquals => *value != rule.value,
        StringOperator::Contains => value.contains(&rule.value),
        StringOperator::NotContains => !value.contains(&rule.value),
        StringOperator::StartsWith => value.starts_with(&rule.value),
        StringOperator::EndsWith => value.ends_with(&rule.value),
        StringOperator::Any => true,
    };
    if !matches {
        return false;
    }
    if let Some(child) = child {
        if !matched.contains(&child) {
            matched.push(child);
        }
    }
    true
}

fn wildcard_matches(
    store: &NodeStore,
    container: NodeId,
    matched: &mut Vec<NodeId>,
    rule: &WildcardRule,
) -> bool {
    let child = get_child(store, container, &rule.name);
    let Some(tag) = lookup_tag(store, container, &rule.name) else {
        return false;
    };

    enum Snapshot {
        Integer(i64),
        Float(f64),
        Text(String),
    }

    let snapshot = match &*tag.borrow() {
        TagValue::Byte(value) => Snapshot::Integer(*value as i64),
        TagValue::Short(value) => Snapshot::Integer(*value as i64),
        TagValue::Int(value) => Snapshot::Integer(*value as i64),
        TagValue::Long(value) => Snapshot::Integer(*value),
        TagValue::Float(value) => Snapshot::Float(*value as f64),
        TagValue::Double(value) => Snapshot::Float(*value),
        TagValue::String(value) => Snapshot::Text(value.clone()),
        _ => return false,
    };

    let matches = match snapshot {
        Snapshot::Integer(tag_value) => match rule.operator {
            // The original only parses the value for Equals/NotEquals; Any
            // never touches the text, so an empty/invalid value still matches.
            WildcardOperator::Any => true,
            _ => {
                let Ok(value) = parse_i64_required(&rule.value) else {
                    return false;
                };
                match rule.operator {
                    WildcardOperator::Equals => tag_value == value,
                    WildcardOperator::NotEquals => tag_value != value,
                    WildcardOperator::Any => true,
                }
            }
        },
        Snapshot::Float(tag_value) => match rule.operator {
            WildcardOperator::Any => true,
            _ => {
                let Some(value) = parse_f64(&rule.value) else {
                    return false;
                };
                match rule.operator {
                    WildcardOperator::Equals => tag_value == value,
                    WildcardOperator::NotEquals => tag_value != value,
                    WildcardOperator::Any => true,
                }
            }
        },
        Snapshot::Text(tag_value) => match rule.operator {
            WildcardOperator::Equals => tag_value == rule.value,
            WildcardOperator::NotEquals => tag_value != rule.value,
            WildcardOperator::Any => true,
        },
    };

    if !matches {
        return false;
    }
    if let Some(child) = child {
        if !matched.contains(&child) {
            matched.push(child);
        }
    }
    true
}
/// `long.Parse` (throws on invalid input, which the original catches).
fn parse_i64_required(text: &str) -> Result<i64, ()> {
    parse_i64(text).ok_or(())
}

/// `SearchWorker` traversal.
///
/// * Expands each node that is not expanded, remembering to collapse it again
///   when it was not modified.
/// * Tests tag nodes before descending.
/// * When `terminate` is true, stops at the first match and leaves the path
///   expanded (matching the early `yield return`).
pub fn walk<F, G, H>(
    store: &mut NodeStore,
    root: NodeId,
    terminate: bool,
    test: &mut F,
    discover: &mut G,
    collapse: &mut H,
) where
    F: FnMut(&mut NodeStore, NodeId) -> bool,
    G: FnMut(&mut NodeStore, NodeId),
    H: FnMut(&mut NodeStore, NodeId),
{
    enum Step {
        Enter(NodeId),
        Collapse(NodeId),
    }
    let mut stack = vec![Step::Enter(root)];
    while let Some(step) = stack.pop() {
        match step {
            Step::Enter(id) if store.is_alive(id) => {
                let expanded = store.is_expanded(id);
                if !expanded && store.expand(id).is_err() {
                    continue;
                }
                if store.is_tag_node(id) && test(store, id) {
                    discover(store, id);
                    if terminate {
                        break;
                    }
                }
                if store.is_alive(id) {
                    if !expanded {
                        stack.push(Step::Collapse(id));
                    }
                    stack.extend(store.children(id).iter().rev().copied().map(Step::Enter));
                }
            }
            Step::Collapse(id) if store.is_alive(id) && !store.is_modified(id) => {
                store.collapse(id);
                collapse(store, id);
            }
            _ => {}
        }
    }
}

/// `NameValueSearchState.TestNode`: case-insensitive substring search over
/// `NodeName` and `NodeDisplay`.
pub fn matches_name_value(
    store: &NodeStore,
    node: NodeId,
    name_filter: Option<&str>,
    value_filter: Option<&str>,
) -> bool {
    matches_name_value_in(store, node, name_filter, value_filter, I18n::default())
}

/// Match literal names and the same localized label displayed in the tree.
pub fn matches_name_value_in(
    store: &NodeStore,
    node: NodeId,
    name_filter: Option<&str>,
    value_filter: Option<&str>,
    i18n: I18n,
) -> bool {
    let mut name_ok = name_filter.is_none();
    let mut value_ok = value_filter.is_none();

    if let Some(filter) = name_filter {
        if let Some(name) = store.node_name(node) {
            name_ok = contains_ignore_case(&name, filter);
        }
    }
    if let Some(filter) = value_filter {
        let display = store.node_text(node).render(i18n);
        value_ok = contains_ignore_case(&display, filter);
    }
    name_ok && value_ok
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// `ContainerRuleSearchState.TestNode`
pub fn matches_rule(
    store: &NodeStore,
    node: NodeId,
    rule: &Rule,
    matched: &mut Vec<NodeId>,
) -> bool {
    if !store.is_compound_tag_node(node) {
        return false;
    }
    rule.matches(store, node, matched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::default_tag_shared;
    use crate::store::shared_from_tag;
    use crate::store::NodeKind;
    use nbt_format::Tag;

    fn store_with_compound() -> (NodeStore, NodeId) {
        let mut store = NodeStore::new();
        let compound = default_tag_shared(TagType::Compound);
        {
            let crate::shared::TagValue::Compound(ref mut map) = &mut *compound.borrow_mut() else {
                panic!()
            };
            map.add("Health", shared_from_tag(&Tag::Short(20)));
            map.add("Name", shared_from_tag(&Tag::String("Steve".into())));
            map.add("Byte", shared_from_tag(&Tag::Byte(255)));
        }
        let id = store.add_root(NodeKind::Tag { tag: compound });
        (store, id)
    }

    #[test]
    fn numeric_rule_uses_unsigned_byte() {
        let (store, root) = store_with_compound();
        let rule = Rule::integral(TagType::Byte, "Byte", NumericOperator::GreaterThan, 200);
        let mut matched = Vec::new();
        assert!(rule.matches(&store, root, &mut matched));
    }

    #[test]
    fn string_operators() {
        let (store, root) = store_with_compound();
        let rule = Rule::String(StringRule {
            name: "Name".into(),
            value: "tev".into(),
            operator: StringOperator::Contains,
        });
        let mut matched = Vec::new();
        assert!(rule.matches(&store, root, &mut matched));
    }

    #[test]
    fn groups_short_circuit() {
        let (store, root) = store_with_compound();
        let true_rule = Rule::integral(TagType::Short, "Health", NumericOperator::Equals, 20);
        let false_rule = Rule::integral(TagType::Short, "Health", NumericOperator::Equals, 21);
        let union = Rule::Union(GroupRule {
            rules: vec![false_rule.clone(), true_rule.clone()],
        });
        let intersect = Rule::Intersect(GroupRule {
            rules: vec![false_rule, true_rule],
        });
        assert!(union.matches(&store, root, &mut Vec::new()));
        assert!(!intersect.matches(&store, root, &mut Vec::new()));
    }

    #[test]
    fn name_value_search_is_case_insensitive() {
        let (mut store, root) = store_with_compound();
        store.expand(root).unwrap();
        let child = store
            .children(root)
            .iter()
            .copied()
            .find(|&child| store.node_name(child).as_deref() == Some("Name"))
            .unwrap();
        assert!(matches_name_value(&store, child, Some("na"), Some("steve")));
        assert!(!matches_name_value(&store, child, Some("zzz"), None));
    }
    #[test]
    fn wildcard_any_does_not_parse_the_value() {
        let mut store = NodeStore::new();
        let root = store.add_root(NodeKind::Tag {
            tag: default_tag_shared(TagType::Compound),
        });
        store.expand(root).unwrap();
        let byte = crate::shared::default_tag_shared(TagType::Byte);
        store.add_named_tag_copy(root, "Flag", &byte);
        let rule = Rule::Wildcard(WildcardRule {
            name: "Flag".to_string(),
            value: "not a number".to_string(),
            operator: WildcardOperator::Any,
        });
        let mut matched = Vec::new();
        assert!(matches_rule(&store, root, &rule, &mut matched));
        assert_eq!(matched.len(), 1);
    }
}
