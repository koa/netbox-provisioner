//! Writes the board table of `hw_facts` to the device types in NetBox as board profiles, once
//! (`docs/concepts/board-profiles.md`). Uses `config.yaml` from the current directory.
//!
//!     cargo run -p backend --example export_board_profiles            # what would be written
//!     cargo run -p backend --example export_board_profiles -- --json  # the profiles as JSON
//!     cargo run -p backend --example export_board_profiles -- --write # writes them
//!
//! Without `--write` nothing is changed. A device type that has a profile keeps it; one named
//! for boards with different profiles is left out. Writing needs `allow_netbox_write` and
//! `netbox_write_token`.
use backend::board_export::{self, Entry, Skipped};
use backend::netbox::rest::NetboxRest;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--json") {
        let profiles: serde_json::Map<String, serde_json::Value> =
            board_export::profiles().into_iter().collect();
        println!("{}", serde_json::to_string_pretty(&profiles)?);
        return Ok(());
    }
    let write = args.iter().any(|arg| arg == "--write");
    let rest = NetboxRest::reader()?;
    let device_types = board_export::device_types(&rest).await?;
    let entries = board_export::plan(&device_types);
    let writer = if write {
        Some(NetboxRest::writer(
            "netbox-provisioner: board profiles of the board table",
        )?)
    } else {
        None
    };
    let (mut written, mut kept) = (0, 0);
    for entry in &entries {
        match entry {
            Entry::Write {
                id, model, board, ..
            } => {
                if let Some(writer) = &writer {
                    board_export::write(writer, entry).await?;
                    println!("geschrieben  {model} (#{id}): Profil von {board}");
                } else {
                    println!("würde setzen {model} (#{id}): Profil von {board}");
                }
                written += 1;
            }
            Entry::Skip { id, model, reason } => match reason {
                Skipped::NoBoard => {}
                Skipped::Same => {
                    kept += 1;
                    println!("schon so     {model} (#{id})");
                }
                Skipped::HasOther => {
                    kept += 1;
                    println!("hat eins     {model} (#{id}): bleibt, wie es ist");
                }
                Skipped::Ambiguous(boards) => {
                    kept += 1;
                    println!(
                        "uneindeutig  {model} (#{id}): {}; von Hand wählen",
                        boards.join(", ")
                    );
                }
            },
        }
    }
    println!(
        "{} {written}, übrig {kept}{}",
        if write {
            "geschrieben:"
        } else {
            "zu schreiben:"
        },
        if write {
            ""
        } else {
            " (mit --write schreiben)"
        }
    );
    if device_types.len() >= 1000 {
        println!("Achtung: NetBox gab 1000 Device Types, es können mehr sein.");
    }
    Ok(())
}
