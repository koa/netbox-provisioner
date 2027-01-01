//! Reads every table mikrotik-model knows from one device and names, per row, each field the
//! model requires but the row lacks: such a row fails the whole table's read ("Undefined
//! field", lte-16's OSPF areas without `disabled`). Read-only, like `print_device`; uses
//! `config.yaml` from the current directory and its `management_proxy`, if there is one.
//!
//!     cargo run -p backend --example missing_fields -- <address> <credentials>
//!
//! A field is required where the model has it without `o`, `mu`, `default=` and `monitor-only`. A required
//! read-only field fails the reads with the state only, the others every read. A table the device
//! hasn't (a package missing) is only counted.
use backend::{
    config::CONFIG,
    device::{
        access::{Session, observe},
        direct, proxied_stream,
    },
};
use mikrotik_api::{
    command::Observe,
    prelude::{Connection, Generation, RawCommand},
};
use std::{collections::BTreeMap, net::IpAddr};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let address: IpAddr = args.next().expect("address").parse()?;
    let name = args.next().expect("credentials name");
    let credentials = CONFIG
        .mikrotik_credentials
        .get(name.as_str())
        .ok_or_else(|| anyhow::anyhow!("no credentials {name}"))?;
    let (user, password) = (
        credentials.user().as_bytes(),
        credentials.password().map(str::as_bytes),
    );
    let generation = Generation::default();
    let connection = match proxied_stream(address, 8728).await? {
        Some(stream) => Connection::connect_with_stream(stream, user, password, generation).await?,
        None => Connection::connect(direct(address, 8728), user, password, generation).await?,
    };
    let device = Session::new(connection);
    let (mut read, mut absent, mut lacking) = (0, 0, 0);
    // a path can be in the model more than once (a config and a read-only view): its required
    // fields together, each with whether it is read-only
    let mut tables: BTreeMap<String, BTreeMap<String, bool>> = BTreeMap::new();
    for entity in mikrotik_model_generator::known_entities() {
        let path = format!("/{}", entity.path.join("/"));
        let required = tables.entry(path).or_default();
        for field in &entity.fields {
            // a field only `monitor` gives (`monitor-only`, a PoE port's `poe-out-status`)
            // isn't in the print
            let monitor_only =
                field.monitor == mikrotik_model_generator::model::MonitorVariant::Exclusive;
            if !field.is_optional && !field.is_multiple && field.default.is_none() && !monitor_only
            {
                required.insert(field.name.to_string(), field.is_read_only);
            }
        }
    }
    for (path, required) in tables {
        let print = RawCommand::<Observe>::new(format!("{path}/print").into_bytes());
        let rows = match observe(&device, &print).await {
            Ok(rows) => rows,
            Err(_) => {
                absent += 1;
                continue;
            }
        };
        read += 1;
        for row in &rows {
            let missing = required
                .iter()
                .filter(|(field, _)| !row.contains_key(field.as_str()))
                .map(|(field, read_only)| match read_only {
                    true => format!("{field} (ro)"),
                    false => field.clone(),
                })
                .collect::<Vec<_>>();
            if missing.is_empty() {
                continue;
            }
            lacking += 1;
            let who = ["name", ".id", "interface", "address"]
                .iter()
                .find_map(|key| row.get(*key).cloned().flatten())
                .unwrap_or_default();
            println!("{path} {who}: {}", missing.join(", "));
        }
    }
    println!("{read} tables read, {absent} not on the device, {lacking} rows lacking fields");
    Ok(())
}
