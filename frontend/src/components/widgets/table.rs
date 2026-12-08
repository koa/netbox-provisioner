//! Scope: What the UI's tables share on PatternFly's `ComposableTable`: a head of plain column
//! names; not a table's rows, nor a head that sorts (`pages::condition`).
use patternfly_yew::prelude::{TableColumn, TableHeader};
use yew::{Html, html, html_nested};

/// A table's head naming its columns, none sorting; its columns are numbered in order.
pub fn plain_head(labels: &[&'static str]) -> Html {
    let columns = labels.iter().enumerate().map(
        |(index, label)| html_nested!(<TableColumn<usize> {index} label={label.to_string()}/>),
    );
    html! {
        <TableHeader<usize> hide_actions=true>{ for columns }</TableHeader<usize>>
    }
}
