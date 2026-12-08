//! Scope: A dialog over the page: patternfly-yew's `Modal` on a backdrop of its own; not what a
//! dialog shows.
//!
//! patternfly-yew's `BackdropViewer` takes the content once (`Backdropper::open` with `Html`), so
//! a dialog opened there would never show its component's later state: each dialog stays in its
//! component's tree and is rendered into the body (a portal), so its backdrop covers the
//! masthead too. Its look on a phone is `local.css` (`div.pf-v6-c-backdrop.dialog`).
use patternfly_yew::prelude::{Bullseye, Modal, ModalVariant};
use yew::{
    AttrValue, Callback, Children, Html, Properties, create_portal, function_component, html,
    use_effect_with,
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
    let dialog = html! {
        <div class="pf-v6-c-backdrop dialog">
            <Bullseye>
                <Modal
                    title={props.title.to_string()}
                    description={props.description.to_string()}
                    variant={props.variant}
                    onclose={props.onclose.clone()}
                    disable_close_click_outside={props.keep_open_outside}
                    footer={props.footer.clone()}
                >
                    { for props.children.iter() }
                </Modal>
            </Bullseye>
        </div>
    };
    create_portal(dialog, gloo::utils::body().into())
}

/// PatternFly's class on the body while a backdrop is open: the page below doesn't scroll.
const BACKDROP_OPEN: &str = "pf-v6-c-backdrop__open";
