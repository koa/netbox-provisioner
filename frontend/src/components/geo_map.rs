//! Scope: The map of the sites: each site as one point at its place in NetBox, coloured by its
//! overall state, and the links between sites; not the network map of the devices
//! (`network_map`).
//!
//! Leaflet (`leaflet`, the cable-editor's way) over swisstopo's national map or aerial image,
//! loaded by the browser from `wmts.geo.admin.ch` (the CSP lets in its images). Polled like the
//! network map, from the same `networkState` of every site (`summary`). The map owns its
//! `div`: it is created once rendered and its layers are replaced as a whole on every answer.
//! With `site` it is fitted to that site and its neighbours, else to every site.
use crate::{
    error::FrontendError,
    graphql::{
        RETRY,
        authenticated::geo_map::{GeoMap as GeoMapQuery, GeoSite},
        authenticated::network_map::NetworkState as State,
        request,
    },
    i18n::geo_map as t,
    local_storage,
    routes::{AppRoute, SiteView},
};
use cynic::QueryBuilder;
use gloo::timers::future::sleep;
use js_sys::{Array, Function, Object, Reflect};
use leaflet::{
    CircleMarker, CircleOptions, LatLng, LatLngBounds, Layer, Map, MapOptions, MouseEvent,
    MouseEvents, Polyline, PolylineOptions, TileLayer, TileLayerOptions, Tooltip, TooltipOptions,
};
use std::{cell::Cell, collections::BTreeMap, rc::Rc, time::Duration};
use summary::{Health, SiteLink, SiteSummary, route_points, summarize};
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::HtmlElement;
use yew::{Component, Context, Html, NodeRef, Properties, classes, html, html::Scope};
use yew_nested_router::{components::Link, prelude::RouterContext};

pub mod summary;

/// How often the state is asked anew, as the network map does.
const POLL: Duration = Duration::from_secs(5);

#[derive(Properties, PartialEq)]
pub struct GeoMapProps {
    /// the site to show with its neighbours; every site without
    #[prop_or_default]
    pub site: Option<u32>,
}

pub enum GeoMapMsg {
    Loaded(Box<(State, Vec<GeoSite>)>),
    Error(FrontendError),
}

/// The map of the sites (`docs/network-map.md`, "Landkarte").
pub struct GeoMap {
    container: NodeRef,
    map: Option<LeafletMap>,
    loaded: Option<(State, Vec<GeoSite>)>,
    error: Option<FrontendError>,
    alive: Rc<Cell<bool>>,
    /// fitted once to what it shows, then left where the user moves it
    fitted: bool,
}

/// The Leaflet map, its backgrounds and the layers drawn last.
struct LeafletMap {
    map: Map,
    layers: Vec<Layer>,
    /// must live as long as the map
    _listeners: Vec<Closure<dyn Fn(JsValue)>>,
}

impl Drop for LeafletMap {
    fn drop(&mut self) {
        self.map.remove();
    }
}

impl Component for GeoMap {
    type Message = GeoMapMsg;
    type Properties = GeoMapProps;

    fn create(ctx: &Context<Self>) -> Self {
        let alive = Rc::new(Cell::new(true));
        poll(ctx.link().clone(), alive.clone());
        Self {
            container: NodeRef::default(),
            map: None,
            loaded: None,
            error: None,
            alive,
            fitted: false,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            GeoMapMsg::Loaded(loaded) => {
                self.error = None;
                self.loaded = Some(*loaded);
            }
            GeoMapMsg::Error(error) => self.error = Some(error),
        }
        true
    }

    fn changed(&mut self, _ctx: &Context<Self>, _old: &Self::Properties) -> bool {
        self.fitted = false;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let error = self.error.as_ref().map(FrontendError::to_html);
        let (summaries, unplaced) = match &self.loaded {
            Some((state, sites)) => {
                let (summaries, _) = summarize(state);
                let unplaced = sites
                    .iter()
                    .filter(|s| s.latitude.is_none() || s.longitude.is_none())
                    .filter(|s| summaries.contains_key(&s.id))
                    .cloned()
                    .collect::<Vec<_>>();
                (summaries, unplaced)
            }
            None => (BTreeMap::new(), Vec::new()),
        };
        // with a site, only it and its neighbours' problems
        let shown = |id: i32| match ctx.props().site.map(|s| s as i32) {
            None => true,
            Some(site) => {
                id == site
                    || self.loaded.as_ref().is_some_and(|(state, _)| {
                        summarize(state)
                            .1
                            .iter()
                            .any(|l| (l.a == site && l.b == id) || (l.b == site && l.a == id))
                    })
            }
        };
        let troubled: Vec<(&i32, &SiteSummary)> = summaries
            .iter()
            .filter(|(id, s)| !s.problems.is_empty() && shown(**id))
            .collect();
        html! {
            <>
                {error}
                <p class="geo-legend">
                    <span class="geo-dot up"/>{t::UP}
                    <span class="geo-dot degraded"/>{t::DEGRADED}
                    <span class="geo-dot down"/>{t::DOWN}
                    <span class="geo-dot unknown"/>{t::UNKNOWN}
                    {" "}{t::LINES}
                </p>
                // Leaflet owns this div's children; it stays the same element (last sibling)
                if !unplaced.is_empty() {
                    <p class="geo-unplaced">
                        {t::UNPLACED}{" "}
                        { for unplaced.iter().enumerate().map(|(i, site)| html! {
                            <>
                                if i > 0 { {", "} }
                                <Link<AppRoute> to={AppRoute::Site { id: site.id as u32, view: SiteView::Map }}>
                                    {&site.name}
                                    {summaries.get(&site.id).map(|s| format!(" ({})", health_text(s.health)))}
                                </Link<AppRoute>>
                            </>
                        })}
                    </p>
                }
                if !troubled.is_empty() {
                    <ul class="geo-problems">
                        { for troubled.iter().map(|(id, summary)| html! {
                            <li>
                                <span class={classes!("geo-dot", summary.health.class())}/>
                                <Link<AppRoute> to={AppRoute::Site { id: **id as u32, view: SiteView::Map }}>
                                    {&summary.name}
                                </Link<AppRoute>>
                                {": "}
                                {summary.problems.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>().join(", ")}
                            </li>
                        })}
                    </ul>
                }
                <div class="geo-map" ref={self.container.clone()}/>
            </>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, _first_render: bool) {
        if self.map.is_none()
            && let Some(container) = self.container.cast::<HtmlElement>()
        {
            match create_map(&container) {
                Ok(map) => self.map = Some(map),
                Err(error) => log::error!("Cannot create the map of the sites: {error:?}"),
            }
        }
        let (Some(map), Some((state, sites))) = (&mut self.map, &self.loaded) else {
            return;
        };
        let router = ctx
            .link()
            .context::<RouterContext<AppRoute>>(Default::default());
        let router = router.map(|(router, _)| router);
        let (summaries, links) = summarize(state);
        let places: BTreeMap<i32, LatLng> = sites
            .iter()
            .filter(|s| summaries.contains_key(&s.id))
            .filter_map(|s| Some((s.id, LatLng::new(s.latitude?, s.longitude?))))
            .collect();
        for layer in map.layers.drain(..) {
            layer.remove();
        }
        for link in &links {
            if let (Some(a), Some(b)) = (places.get(&link.a), places.get(&link.b)) {
                let names = |id| summaries.get(&id).map(|s| s.name.as_str()).unwrap_or("");
                for layer in link_lines(link, a, b, names(link.a), names(link.b)) {
                    layer.add_to(&map.map);
                    map.layers.push(layer);
                }
            }
        }
        for (id, place) in &places {
            let summary = &summaries[id];
            let router = router.clone();
            let site = *id as u32;
            let layer = site_point(summary, place, move || {
                if let Some(router) = &router {
                    router.push(AppRoute::Site {
                        id: site,
                        view: SiteView::Map,
                    });
                }
            });
            layer.add_to(&map.map);
            map.layers.push(layer);
        }
        if !self.fitted {
            let shown: Vec<&LatLng> = match ctx.props().site.map(|s| s as i32) {
                Some(site) => places
                    .iter()
                    .filter(|(id, _)| {
                        **id == site
                            || links.iter().any(|l| {
                                (l.a == site && l.b == **id) || (l.b == site && l.a == **id)
                            })
                    })
                    .map(|(_, place)| place)
                    .collect(),
                None => places.values().collect(),
            };
            if !shown.is_empty() {
                fit(&map.map, &shown);
                self.fitted = true;
            }
        }
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        self.alive.set(false);
    }
}

fn poll(scope: Scope<GeoMap>, alive: Rc<Cell<bool>>) {
    yew::platform::spawn_local(async move {
        let mut failed = 0;
        while alive.get() {
            match request(scope.clone(), GeoMapQuery::build(())).await {
                Ok(data) => {
                    failed = 0;
                    if alive.get() {
                        scope.send_message(GeoMapMsg::Loaded(Box::new((
                            data.topology.network_state,
                            data.topology.all_sites,
                        ))));
                    }
                    sleep(POLL).await;
                }
                Err(error) => {
                    if alive.get() {
                        scope.send_message(GeoMapMsg::Error(error));
                    }
                    sleep(RETRY[failed.min(RETRY.len() - 1)]).await;
                    failed += 1;
                }
            }
        }
    });
}

/// Center of Switzerland, shown until the sites are there.
const SWITZERLAND: (f64, f64) = (46.8, 8.23);
/// Zoom at most when fitting the map to the sites (one site alone would fill the screen).
const FIT_MAX_ZOOM: f64 = 15.0;
/// swisstopo's maps, enlarged beyond their tiles
const SWISSTOPO_MAX_ZOOM: f64 = 20.0;
/// Where the chosen background is kept, so the next map starts with it
const BACKGROUND_KEY: &str = "geo-map-background";

fn create_map(container: &HtmlElement) -> Result<LeafletMap, JsValue> {
    let map = Map::new_with_element(container, &MapOptions::default())?;
    map.set_view(&LatLng::new(SWITZERLAND.0, SWITZERLAND.1), 8.0);
    let backgrounds = [
        (
            t::BACKGROUND_MAP,
            swisstopo_layer("ch.swisstopo.pixelkarte-farbe", 18.0),
        ),
        (
            t::BACKGROUND_AERIAL,
            swisstopo_layer("ch.swisstopo.swissimage", 20.0),
        ),
    ];
    let chosen = local_storage::stored(BACKGROUND_KEY);
    let shown = backgrounds
        .iter()
        .find(|(label, _)| Some(*label) == chosen.as_deref())
        .unwrap_or(&backgrounds[0]);
    shown.1.add_to(&map);

    // the crate has no layer control: `L.control.layers(choices).addTo(map)`
    let leaflet = Reflect::get(&js_sys::global(), &JsValue::from_str("L"))?;
    let control = Reflect::get(&leaflet, &JsValue::from_str("control"))?;
    let layers: Function = Reflect::get(&control, &JsValue::from_str("layers"))?.dyn_into()?;
    let choices = Object::new();
    for (label, layer) in &backgrounds {
        Reflect::set(&choices, &JsValue::from_str(label), layer.as_ref())?;
    }
    let layers_control = layers.call1(&control, &choices)?;
    let add_to: Function =
        Reflect::get(&layers_control, &JsValue::from_str("addTo"))?.dyn_into()?;
    add_to.call1(&layers_control, map.as_ref())?;

    let remember = Closure::<dyn Fn(JsValue)>::new(|event: JsValue| {
        if let Some(name) = Reflect::get(&event, &JsValue::from_str("name"))
            .ok()
            .and_then(|name| name.as_string())
        {
            local_storage::store(BACKGROUND_KEY, &name);
        }
    });
    let on: Function = Reflect::get(map.as_ref(), &JsValue::from_str("on"))?.dyn_into()?;
    on.call2(
        map.as_ref(),
        &JsValue::from_str("baselayerchange"),
        remember.as_ref(),
    )?;
    Ok(LeafletMap {
        map,
        layers: Vec::new(),
        _listeners: vec![remember],
    })
}

fn swisstopo_layer(layer: &str, max_native_zoom: f64) -> Layer {
    let options = TileLayerOptions::default();
    options.set_max_zoom(SWISSTOPO_MAX_ZOOM);
    options.set_max_native_zoom(max_native_zoom);
    options.set_attribution("© swisstopo".to_string());
    TileLayer::new_options(
        &format!(
            "https://wmts.geo.admin.ch/1.0.0/{layer}/default/current/3857/{{z}}/{{x}}/{{y}}.jpeg"
        ),
        &options,
    )
    .unchecked_into()
}

/// A site as a circle in the colour of its state (`.geo-site`), its name beside it; a click
/// opens its network map.
fn site_point(summary: &SiteSummary, place: &LatLng, on_click: impl Fn() + 'static) -> Layer {
    let options = CircleOptions::default();
    options.set_radius(9.0);
    options.set_class_name(format!("geo-site {}", summary.health.class()));
    let marker = CircleMarker::new_with_options(place, &options);
    marker.on_click(Box::new(move |_: MouseEvent| on_click()));
    let tooltip = TooltipOptions::default();
    tooltip.set_permanent(true);
    tooltip.set_direction("right".to_string());
    tooltip.set_offset(leaflet::Point::new(10.0, 0.0));
    // the crate's bind_tooltip_with_content calls a method Leaflet doesn't have
    let tooltip = Tooltip::new(&tooltip, None);
    tooltip.set_content(&text_element(&summary.name));
    marker.bind_tooltip(&tooltip);
    marker.unchecked_into()
}

/// The links between two sites as one line in the colour of the worst (`.geo-link`), dashed
/// as the network map dashes radio links and tunnels, along each way of its circuits (straight
/// without one); each link on hovering.
fn link_lines(link: &SiteLink, a: &LatLng, b: &LatLng, a_name: &str, b_name: &str) -> Vec<Layer> {
    let options = PolylineOptions::default();
    let kind = if link.tunnel {
        " tunnel"
    } else if link.radio {
        " radio"
    } else {
        ""
    };
    options.set_class_name(format!("geo-link {}{kind}", link.health.class()));
    options.set_weight(4.0);
    let title = link_title(a_name, b_name, link);
    let ends = ((a.lat(), a.lng()), (b.lat(), b.lng()));
    let straight = [Vec::new()];
    let routes = if link.routes.is_empty() {
        &straight[..]
    } else {
        &link.routes[..]
    };
    routes
        .iter()
        .map(|route| {
            let points: Array = route_points(ends.0, ends.1, route)
                .into_iter()
                .map(|(lat, lng)| JsValue::from(LatLng::new(lat, lng)))
                .collect();
            let line: Layer = Polyline::new_with_options(&points, &options).unchecked_into();
            hover_text(&line, &title);
            line
        })
        .collect()
}

/// A text following the pointer over the layer.
fn hover_text(layer: &Layer, text: &str) {
    let options = TooltipOptions::default();
    options.set_sticky(true);
    options.set_direction("top".to_string());
    let tooltip = Tooltip::new(&options, None);
    tooltip.set_content(&text_element(text));
    layer.bind_tooltip(&tooltip);
}

/// `text` as an element for a tooltip: a string Leaflet would take as HTML, and the names come
/// from NetBox. Its lines stay lines (`.geo-text`).
fn text_element(text: &str) -> JsValue {
    let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.create_element("span").ok())
    else {
        return JsValue::from_str("");
    };
    element.set_class_name("geo-text");
    element.set_text_content(Some(text));
    element.into()
}

/// Shows every point, not further in than [`FIT_MAX_ZOOM`].
fn fit(map: &Map, points: &[&LatLng]) {
    let corners: Array = points.iter().map(|p| JsValue::from((*p).clone())).collect();
    let options = Object::new();
    let _ = Reflect::set(
        &options,
        &JsValue::from_str("maxZoom"),
        &JsValue::from_f64(FIT_MAX_ZOOM),
    );
    let _ = Reflect::set(
        &options,
        &JsValue::from_str("padding"),
        &Array::of2(&JsValue::from_f64(40.0), &JsValue::from_f64(40.0)),
    );
    map.fit_bounds_with_options(&LatLngBounds::new_from_list(&corners), &options);
}

/// The health as the legend words it.
fn health_text(health: Health) -> &'static str {
    match health {
        Health::Up => t::UP,
        Health::Degraded => t::DEGRADED,
        Health::Down => t::DOWN,
        Health::Unknown => t::UNKNOWN,
    }
}

/// A line's text on hovering: the two sites, then each link with its state.
fn link_title(a: &str, b: &str, link: &SiteLink) -> String {
    let mut text = format!("{a} – {b}: {}", health_text(link.health));
    for (health, name) in &link.links {
        text.push_str(&format!("\n{name}: {}", health_text(*health)));
    }
    text
}

#[cfg(test)]
mod test;
