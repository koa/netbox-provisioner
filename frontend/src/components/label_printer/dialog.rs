//! Scope: The dialog that asks which text to print as a label, previews it for the tape in the
//! printer and prints it; not where it is opened from.
//!
//! The layout follows the printer's status while the dialog is open (a cartridge changed, the
//! printer connecting), so a missing or unusable tape shows here instead of a preview.
use super::{
    PrinterError,
    layout::{Geometry, TapeStatus},
    render::{load_label_font, render_label},
    run,
};
use crate::{components::widgets::dialog::Dialog, i18n::label_printer as t};
use brady_web_sdk::{BradySdk, image_from_canvas, use_brady};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, FormGroup, ModalVariant, ToggleGroup, ToggleGroupItem,
};
use std::rc::Rc;
use yew::{
    AttrValue, Callback, Html, Properties, function_component, html, html_nested,
    platform::spawn_local, use_effect_with, use_memo, use_state,
};

/// One choice for a label, e.g. the device's name, its name above its place, or its name beside
/// a QR code.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelText {
    /// Name of the choice shown in the dialog.
    pub label: AttrValue,
    /// the lines of text, top first
    pub lines: Rc<[AttrValue]>,
    /// what a QR code before the lines holds, none without one
    pub qr: Option<AttrValue>,
}

impl LabelText {
    pub fn new<L: Into<AttrValue>>(
        label: impl Into<AttrValue>,
        lines: impl IntoIterator<Item = L>,
    ) -> Self {
        LabelText {
            label: label.into(),
            lines: lines.into_iter().map(Into::into).collect(),
            qr: None,
        }
    }

    /// With a QR code holding `content` before the lines.
    pub fn with_qr(self, content: impl Into<AttrValue>) -> Self {
        LabelText {
            qr: Some(content.into()),
            ..self
        }
    }

    /// The lines in one, for the preview's alternative text and the log.
    pub fn text(&self) -> String {
        self.lines
            .iter()
            .map(AttrValue::as_str)
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

#[derive(Properties, PartialEq)]
pub struct PrintLabelDialogProps {
    /// Text choices, the first is preselected. The dialog only offers a choice for several.
    pub texts: Rc<[LabelText]>,
    pub onclose: Callback<()>,
}

/// Prints one label of the chosen text.
#[function_component]
pub fn PrintLabelDialog(props: &PrintLabelDialogProps) -> Html {
    let brady = use_brady();
    let selected = use_state(|| 0);
    let error = use_state(|| None::<PrinterError>);
    let busy = use_state(|| false);
    let font_ready = use_state(|| false);
    {
        let font_ready = font_ready.clone();
        use_effect_with((), move |()| {
            spawn_local(async move {
                if let Err(problem) = load_label_font().await {
                    log::warn!("Label font not loaded: {}", problem.text());
                }
                font_ready.set(true);
            });
        });
    }
    let choice = props
        .texts
        .get(*selected)
        .cloned()
        .unwrap_or_else(|| LabelText::new("", [""]));
    let text = choice.text();
    let geometry = brady
        .as_ref()
        .map(|brady| Geometry::from_status(&TapeStatus::from(&brady.status)));
    let usable = geometry.and_then(Result::ok);
    let preview = use_memo(
        (choice.clone(), usable, *font_ready),
        |(choice, geometry, _)| {
            let geometry = (*geometry)?;
            Some((|| {
                let canvas = render_label(choice, None, &geometry)?;
                let length =
                    geometry.length_mm(f64::from(canvas.width()), f64::from(canvas.height()));
                Ok::<_, PrinterError>((canvas.to_data_url()?, length, geometry.feed_mm()))
            })())
        },
    );
    let Some(brady) = brady else {
        return Html::default();
    };
    let connect = {
        let (sdk, error, busy) = (brady.sdk.clone(), error.clone(), busy.clone());
        Callback::from(move |_| {
            let sdk = sdk.clone();
            run(&error, &busy, async move { Ok(sdk.connect().await?) });
        })
    };
    let body = match (&geometry, &*preview) {
        (Some(Err(why)), _) => {
            let problem = PrinterError::from(*why);
            let connect_button = (!brady.status.connected).then(|| {
                html! {
                    <Button variant={ButtonVariant::Primary} label={t::CONNECT}
                        onclick={connect} disabled={*busy}/>
                }
            });
            html! {
                <>
                    <Alert inline=true r#type={AlertType::Info} title={problem.text()}/>
                    {connect_button}
                </>
            }
        }
        (_, Some(Ok((source, length, feed)))) => html! {
            <>
                <img src={source.clone()} alt={text.clone()} class="label-printer__preview"/>
                {t::preview_caption(*length, *feed)}
            </>
        },
        (_, Some(Err(problem))) => html! {
            <Alert inline=true r#type={AlertType::Danger} title={problem.text()}/>
        },
        _ => Html::default(),
    };
    let choices = (props.texts.len() > 1).then(|| {
        let items = props.texts.iter().enumerate().map(|(index, choice)| {
            let onchange = {
                let selected = selected.clone();
                Callback::from(move |()| selected.set(index))
            };
            html_nested! {
                <ToggleGroupItem text={choice.label.to_string()} selected={index == *selected} {onchange}/>
            }
        });
        html! {
            <FormGroup label={t::TEXT}>
                <ToggleGroup>{for items}</ToggleGroup>
            </FormGroup>
        }
    });
    let onprint = {
        let (sdk, onclose, choice) = (brady.sdk.clone(), props.onclose.clone(), choice.clone());
        let (error, busy) = (error.clone(), busy.clone());
        Callback::from(move |_| {
            let Some(geometry) = usable else {
                return;
            };
            let (sdk, onclose, choice) = (sdk.clone(), onclose.clone(), choice.clone());
            run(&error, &busy, async move {
                print_label(&sdk, &choice, geometry).await?;
                onclose.emit(());
                Ok(())
            });
        })
    };
    let footer = html! {
        <>
            <Button variant={ButtonVariant::Primary} label={t::PRINT} onclick={onprint}
                disabled={usable.is_none() || *busy}/>
            <Button variant={ButtonVariant::Link} label={crate::i18n::common::CANCEL}
                onclick={props.onclose.reform(|_| ())}/>
        </>
    };
    let failed = error.as_ref().map(|problem| {
        html! { <Alert inline=true r#type={AlertType::Danger} title={problem.text()}/> }
    });
    html! {
        <Dialog title={t::PRINT} variant={ModalVariant::Small} onclose={props.onclose.clone()}
            {footer}>
            {choices}
            <FormGroup label={t::PREVIEW}>{body}</FormGroup>
            {failed}
        </Dialog>
    }
}

/// Draws `label` for `geometry` and prints it.
async fn print_label(
    sdk: &BradySdk,
    label: &LabelText,
    geometry: Geometry,
) -> Result<(), PrinterError> {
    log::debug!("Label {label:?} with {geometry:?} on {:?}", sdk.status());
    let image = image_from_canvas(&render_label(label, None, &geometry)?).await?;
    sdk.print_all_offset(std::slice::from_ref(&image), geometry.x_offset_inch, 0.0)
        .await?;
    Ok(())
}
