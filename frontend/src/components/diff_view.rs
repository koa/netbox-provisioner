//! Scope: The views of a diff wherever one is shown (device page, batch apply, helper preview,
//! site check): its summary by table, the changed fields, the script and the script back; not
//! what is shown around it.
use crate::{
    components::widgets::table::plain_head,
    graphql::authenticated::types::{
        CfgDiff, DiffConcern, DiffValue, EntryChange, EntryChangeKind, TableChanges,
    },
    i18n::{diff, diff_view as t},
};
use patternfly_yew::prelude::{
    CodeBlock, CodeBlockCode, Color, ComposableTable, ExpandableSection, Label, Tab, TableBody,
    TableData, TableMode, TableRow, Tabs,
};
use yew::{Html, Properties, function_component, html, html_nested, use_state};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DiffViewProps {
    pub diff: CfgDiff,
    /// with the summary as first tab; without where it is shown next to it already (the site
    /// check's details)
    #[prop_or(true)]
    pub summary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Summary,
    Fields,
    Script,
    Revert,
}

/// The diff in tabs, the summary first.
#[function_component]
pub fn DiffView(props: &DiffViewProps) -> Html {
    let first = if props.summary {
        View::Summary
    } else {
        View::Fields
    };
    let view = use_state(|| first);
    let onselect = {
        let view = view.clone();
        move |shown| view.set(shown)
    };
    let diff = &props.diff;
    let mut tabs = Vec::new();
    if props.summary {
        tabs.push(html_nested! {
            <Tab<View> index={View::Summary} title={t::SUMMARY}>{summary(diff)}</Tab<View>>
        });
    }
    tabs.push(html_nested! {
        <Tab<View> index={View::Fields} title={t::FIELDS}>{fields(&diff.entries)}</Tab<View>>
    });
    tabs.push(html_nested! {
        <Tab<View> index={View::Script} title={t::SCRIPT}>
            <CodeBlock><CodeBlockCode>{diff.script.clone()}</CodeBlockCode></CodeBlock>
        </Tab<View>>
    });
    tabs.push(html_nested! {
        <Tab<View> index={View::Revert} title={t::REVERT}>
            <p class="diff-hint">{t::REVERT_HINT}</p>
            <CodeBlock><CodeBlockCode>{diff.revert_script.clone()}</CodeBlockCode></CodeBlock>
        </Tab<View>>
    });
    html! {
        <div class="diff-view">
            <Tabs<View> selected={*view} {onselect}>{ for tabs }</Tabs<View>>
        </div>
    }
}

/// How many changes the tables have; none: the device is as NetBox has it.
pub fn total(tables: &[TableChanges]) -> u32 {
    tables
        .iter()
        .map(|table| (table.added + table.changed + table.removed) as u32)
        .sum()
}

/// What needs a closer look, by the entries' concerns (the backend's, `DiffConcern`): addresses
/// and static leases removed, OSPF, bridge ports.
fn closer_look(entries: &[EntryChange]) -> Vec<String> {
    let count = |concern: DiffConcern| {
        entries
            .iter()
            .filter(|entry| entry.concern == Some(concern))
            .count() as i64
    };
    let mut closer_look = Vec::new();
    let addresses = count(DiffConcern::RemovesAddress);
    if addresses > 0 {
        closer_look.push(t::removes_addresses(addresses));
    }
    let leases = count(DiffConcern::RemovesLease);
    if leases > 0 {
        closer_look.push(t::removes_leases(leases));
    }
    if count(DiffConcern::Ospf) > 0 {
        closer_look.push(t::TOUCHES_OSPF.to_string());
    }
    if count(DiffConcern::BridgePort) > 0 {
        closer_look.push(t::TOUCHES_BRIDGE_PORTS.to_string());
    }
    closer_look
}

/// How many lines of the changes in words show before the rest opens.
const SHOWN_IN_WORDS: usize = 12;

/// The changes counted, what needs a closer look, each table's count, and every change in
/// words, those needing a closer look first and marked.
fn summary(diff: &CfgDiff) -> Html {
    let closer_look = closer_look(&diff.entries);
    let mut entries = diff.entries.iter().collect::<Vec<_>>();
    // stable: the script's order within each
    entries.sort_by_key(|entry| entry.concern.is_none());
    let rest = entries.split_off(entries.len().min(SHOWN_IN_WORDS));
    let more = t::show_all(diff.entries.len());
    html! {
        <div class="diff-summary">
            <strong>{t::changes(total(&diff.tables))}</strong>
            { for closer_look.into_iter().map(|text| html!(<>{", "}<strong>{text}</strong></>)) }
            <div>{diff::table_list(&diff.tables)}</div>
            if !entries.is_empty() {
                <h4 class="diff-in-words-title">{t::IN_WORDS}</h4>
                <ul class="diff-in-words">{ for entries.into_iter().map(in_words) }</ul>
                if !rest.is_empty() {
                    <ExpandableSection toggle_text_hidden={more.clone()} toggle_text_expanded={more}>
                        <ul class="diff-in-words">{ for rest.into_iter().map(in_words) }</ul>
                    </ExpandableSection>
                }
            }
        </div>
    }
}

/// The fields naming an entry the script adds, which has no key yet: the first of them it has.
const NAMING_FIELDS: [&str; 6] = ["name", "address", "interface", "comment", "ssid", "list"];

/// One change in words, marked where it needs a closer look.
fn in_words(entry: &EntryChange) -> Html {
    let what = t::noun(&entry.table)
        .map(str::to_string)
        .unwrap_or_else(|| format!("/{}", entry.table));
    let named = entry.entry.clone().or_else(|| {
        NAMING_FIELDS.iter().find_map(|name| {
            entry
                .fields
                .iter()
                .find(|field| field.field == *name)
                .and_then(|field| field.after.as_ref()?.shown())
                .map(|value| format!("{name}={value}"))
        })
    });
    let fields = match entry.kind {
        EntryChangeKind::Set => entry
            .fields
            .iter()
            .map(|field| field.field.as_str())
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let line = t::entry_line(
        diff::word_kind(&entry.kind),
        &what,
        named.as_deref(),
        &fields,
    );
    html! {
        <li>
            if entry.concern.is_some() {
                <Label compact=true color={Color::Orange} label={t::CLOSER_LOOK}/>{" "}
            }
            {line}
        </li>
    }
}

/// The summary in one line, as high as a line of text (the site check's rows): what doesn't
/// fit ends in „…“ and is in the tooltip.
pub fn summary_line(diff: &CfgDiff) -> Html {
    let tables = &diff.tables;
    let closer_look = closer_look(&diff.entries);
    let list = diff::table_list(tables);
    let mut whole = t::changes(total(tables));
    for text in &closer_look {
        whole.push_str(", ");
        whole.push_str(text);
    }
    whole.push_str(": ");
    whole.push_str(&list);
    html! {
        <span class="diff-line" title={whole}>
            <strong>{t::changes(total(tables))}</strong>
            { for closer_look.into_iter().map(|text| html!(<>{", "}<strong>{text}</strong></>)) }
            {": "}{list}
        </span>
    }
}

fn value(value: &Option<DiffValue>) -> Html {
    match value {
        Some(DiffValue::ShownValue(shown)) if shown.secret => html! {
            <>
                <code>{shown.value.clone()}</code>
                {" "}
                <span class="pf-v6-u-text-color-subtle">{format!("({})", t::SECRET)}</span>
            </>
        },
        Some(DiffValue::ShownValue(shown)) => html!(<code>{shown.value.clone()}</code>),
        Some(_) => html! {
            <span class="pf-v6-u-text-color-subtle" title={t::MASKED_HINT}>
                <em>{t::MASKED}</em>
            </span>
        },
        None => html!({ t::NONE }),
    }
}

/// Each entry with its fields before and after, like two rows of a table compared: one table,
/// so the columns line up across the entries, each entry a group under its own head.
fn fields(entries: &[EntryChange]) -> Html {
    html! {
        <div class="diff-fields">
            <ComposableTable mode={TableMode::Compact}>
                {plain_head(&[t::FIELD, t::BEFORE, t::AFTER])}
                { for entries.iter().map(entry_rows) }
            </ComposableTable>
        </div>
    }
}

fn entry_rows(entry: &EntryChange) -> Html {
    html! {
        <TableBody>
            <TableRow class="diff-entry">
                <TableData colspan={3}>
                    <strong>{format!("/{}", entry.table)}</strong>
                    {" "}
                    {diff::kind(&entry.kind)}
                    if let Some(key) = &entry.entry {
                        {" "}<code>{key.clone()}</code>
                    }
                </TableData>
            </TableRow>
            { for entry.fields.iter().map(|field| html! {
                <TableRow>
                    <TableData>{field.field.clone()}</TableData>
                    <TableData class="pf-v6-u-text-color-subtle">{value(&field.before)}</TableData>
                    <TableData class="diff-after">{value(&field.after)}</TableData>
                </TableRow>
            }) }
        </TableBody>
    }
}
