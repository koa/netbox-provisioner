//! Scope: A dialog over the page: patternfly-yew's `Modal` on a backdrop of its own; not what a
//! dialog shows.
//!
//! patternfly-yew's `BackdropViewer` takes the content once (`Backdropper::open` with `Html`), so
//! a dialog opened there would never show its component's later state: each dialog stays in its
//! component's tree and is rendered into the body (a portal), so its backdrop covers the
//! masthead too. Its look on a phone is `local.css` (`div.pf-v6-c-backdrop.dialog`).
//!
//! A click beside it is a press on its own backdrop, not on its box: `Modal`'s own click away
//! counts any press outside its box, so a dialog opened from a dialog (in the body too, beside
//! it) closed the one below at every press in it, and with it itself. Escape likewise closes
//! only the dialog on top, the last one in the body.
use patternfly_yew::prelude::{Bullseye, Modal, ModalVariant};
use wasm_bindgen::JsCast;
use web_sys::{Element, Node};
use yew::{
    AttrValue, Callback, Children, Html, MouseEvent, NodeRef, Properties, create_portal,
    function_component, html, use_effect_with, use_node_ref,
};

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct DialogProps {
    pub title: AttrValue,
    #[prop_or_default]
    pub description: AttrValue,
    pub variant: ModalVariant,
    pub onclose: Callback<()>,
    /// a click beside it doesn't close it (a form whose input would be lost)
    #[prop_or_default]
    pub keep_open_outside: bool,
    #[prop_or_default]
    pub footer: Option<Html>,
    pub children: Children,
}

/// A dialog over the page; the page below doesn't scroll while it is open.
#[function_component]
pub fn Dialog(props: &DialogProps) -> Html {
    use_effect_with((), |()| {
        let body = gloo::utils::body();
        body.class_list().add_1(BACKDROP_OPEN).ok();
        move || {
            body.class_list().remove_1(BACKDROP_OPEN).ok();
        }
    });
    let backdrop = use_node_ref();
    use_effect_with(props.onclose.clone(), {
        let backdrop = backdrop.clone();
        move |onclose: &Callback<()>| {
            let onclose = onclose.clone();
            let listener =
                gloo::events::EventListener::new(&gloo::utils::window(), "keydown", move |event| {
                    let escape = event
                        .dyn_ref::<yew::KeyboardEvent>()
                        .is_some_and(|event| event.key() == "Escape");
                    if escape && on_top(&backdrop) {
                        onclose.emit(());
                    }
                });
            move || drop(listener)
        }
    });
    let onmousedown = (!props.keep_open_outside).then(|| {
        let backdrop = backdrop.clone();
        let onclose = props.onclose.clone();
        Callback::from(move |event: MouseEvent| {
            if beside_box(&backdrop, &event) {
                onclose.emit(());
            }
        })
    });
    let dialog = html! {
        <div class="pf-v6-c-backdrop dialog" ref={backdrop} {onmousedown}>
            <Bullseye>
                <Modal
                    title={props.title.to_string()}
                    description={props.description.to_string()}
                    variant={props.variant}
                    onclose={props.onclose.clone()}
                    disable_close_click_outside=true
                    disable_close_escape=true
                    footer={props.footer.clone()}
                >
                    { for props.children.iter() }
                </Modal>
            </Bullseye>
        </div>
    };
    create_portal(dialog, gloo::utils::body().into())
}

/// Whether the press is on this dialog's backdrop and not in its box: one in another dialog
/// (beside it in the body) is neither.
fn beside_box(backdrop: &NodeRef, event: &MouseEvent) -> bool {
    let Some(backdrop) = backdrop.cast::<Element>() else {
        return false;
    };
    let Some(target) = event.target().and_then(|t| t.dyn_into::<Node>().ok()) else {
        return false;
    };
    let in_box = backdrop
        .query_selector(".pf-v6-c-modal-box")
        .ok()
        .flatten()
        .is_some_and(|modal| modal.contains(Some(&target)));
    backdrop.contains(Some(&target)) && !in_box
}

/// Whether this dialog is the one on top: the last dialog in the body.
fn on_top(backdrop: &NodeRef) -> bool {
    let last = gloo::utils::document()
        .query_selector_all(".pf-v6-c-backdrop.dialog")
        .ok()
        .and_then(|all| all.item(all.length().checked_sub(1)?));
    let ours = backdrop.cast::<Node>();
    last.is_some_and(|last| ours.is_some_and(|ours| last.is_same_node(Some(&ours))))
}

/// PatternFly's class on the body while a backdrop is open: the page below doesn't scroll.
const BACKDROP_OPEN: &str = "pf-v6-c-backdrop__open";
