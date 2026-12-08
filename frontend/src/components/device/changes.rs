//! Scope: The card „Änderungen“ on the device page: what an apply would change, or why the
//! device can't be reached, and applying with other devices; not „Anwenden“ (the head) nor the
//! setup it shows then (`setup`).
use crate::{
    components::{
        device::batch_apply::{BatchApply, BatchJob},
        diff_view::DiffView,
    },
    graphql::authenticated::types::{ApplyWarning as Warning, CfgDiff},
    i18n::{apply_warning, device as t},
    reading_time::local_time,
};
use patternfly_yew::prelude::{
    Alert, AlertType, Button, ButtonVariant, Card, CardBody, CardHeader, CardTitle,
};
use yew::{Callback, Children, Html, Properties, function_component, html};

/// The planned changes and what applying them would do that NetBox can't show (PoE switched
/// off).
#[derive(Debug, Clone, PartialEq)]
pub struct GeneratedCfg {
    pub diff: CfgDiff,
    pub warnings: Box<[Warning]>,
    /// the login went with the previous password: applying sets the current one, also without a
    /// script
    pub previous_password: bool,
    /// WebFig over HTTPS needs its certificate: applying installs it first, also without a
    /// script
    pub www_certificate_needed: bool,
    /// when the device was read for it (milliseconds since the epoch, from the age it came with)
    pub as_of: f64,
}

impl GeneratedCfg {
    pub fn nothing_to_do(&self) -> bool {
        nothing_to_do(
            &self.diff.script,
            self.previous_password,
            self.www_certificate_needed,
        )
    }
}

/// Applying would change nothing: no script, and neither the password nor WebFig's
/// certificate to set. The head's label and „Anwenden“ go by it too.
pub fn nothing_to_do(script: &str, previous_password: bool, www_certificate_needed: bool) -> bool {
    script.trim().is_empty() && !previous_password && !www_certificate_needed
}

#[derive(Debug, Clone, PartialEq, Properties)]
pub struct ChangesProps {
    pub id: u32,
    /// the device could be reached
    pub reachable: bool,
    /// the changes; `None`: the generator failed (or the device couldn't be reached)
    pub cfg: Option<GeneratedCfg>,
    /// why it couldn't be reached
    pub access_problem: Option<Box<str>>,
    /// why the generator made no configuration
    #[prop_or_default]
    pub generate_problem: Option<Box<str>>,
    /// it answered with another device's name: the button confirming it is this one
    #[prop_or_default]
    pub wrong_identity: Option<Box<str>>,
    #[prop_or_default]
    pub on_confirm_identity: Callback<Box<str>>,
    /// a job runs, or writing is locked
    pub disabled: bool,
    pub on_batch_started: Callback<Vec<BatchJob>>,
    /// shown on an unreachable device: its setup over the neighbor
    #[prop_or_default]
    pub setup: Html,
    /// shown on an unreachable device: the form for another address or other credentials
    #[prop_or_default]
    pub children: Children,
}

/// „Änderungen“.
#[function_component]
pub fn Changes(props: &ChangesProps) -> Html {
    let cfg = props.cfg.as_ref();
    let script = cfg.map(|cfg| cfg.diff.script.as_str()).unwrap_or_default();
    let nothing_to_do = cfg.is_none_or(GeneratedCfg::nothing_to_do);
    let changes = match cfg {
        _ if !props.reachable => {
            html!(<Alert inline=true title={t::UNREACHABLE} r#type={AlertType::Warning}>
            if let Some(problem) = &props.access_problem {
                <p>{problem.as_ref()}</p>
            }
            if let Some(identity) = &props.wrong_identity {
                <p>{t::confirm_identity_hint(identity)}</p>
                <Button
                    variant={ButtonVariant::Secondary}
                    label={t::CONFIRM_IDENTITY}
                    disabled={props.disabled}
                    onclick={props.on_confirm_identity.reform({
                        let identity = identity.clone();
                        move |_| identity.clone()
                    })}
                />
            }
            {props.setup.clone()}
            <p>{t::UNREACHABLE_HINT}</p>
            {props.children.clone()}
        </Alert>)
        }
        None => html!(<Alert inline=true title={t::NOT_GENERATED} r#type={AlertType::Warning}>
            <p>{props.generate_problem.as_deref().unwrap_or(t::NOT_GENERATED_UNKNOWN)}</p>
        </Alert>),
        Some(_) if nothing_to_do => {
            html!(<Alert inline=true title={t::IN_LINE} r#type={AlertType::Success}/>)
        }
        Some(cfg) => html! {<>
            if cfg.www_certificate_needed {
                <Alert inline=true title={t::WWW_CERTIFICATE_NEEDED} r#type={AlertType::Info}>
                    <p>{t::WWW_CERTIFICATE_NEEDED_HINT}</p>
                </Alert>
            }
            if cfg.previous_password {
                <Alert inline=true title={t::PREVIOUS_PASSWORD} r#type={AlertType::Info}>
                    <p>{t::PREVIOUS_PASSWORD_HINT}</p>
                </Alert>
            }
            { for cfg.warnings.iter().map(|warning| html!(
                <Alert inline=true title={apply_warning::describe(warning)} r#type={AlertType::Warning}/>
            ))}
            if !script.trim().is_empty() {
                <DiffView diff={cfg.diff.clone()}/>
            }
        </>},
    };
    html! {
        <Card class="device-cfg">
            <CardHeader><CardTitle>{t::CHANGES}</CardTitle></CardHeader>
            <CardBody>
                if let Some(generated) = cfg {
                    <p class="as-of">{t::as_of(&local_time(generated.as_of))}</p>
                }
                {changes}
                if props.reachable {
                    <BatchApply
                        id={props.id}
                        disabled={props.disabled}
                        on_started={props.on_batch_started.clone()}
                    />
                }
            </CardBody>
        </Card>
    }
}
