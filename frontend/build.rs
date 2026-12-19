use anyhow::Result;
use std::fs;

/// Registers the server's schema for cynic as the default (`graphql::schema`), which checks
/// every query struct against it: written from the backend (feature `schema-from-backend`, the
/// default), else the file `PROVISIONER_SCHEMA` names (the Nix build, `flake.nix`).
fn main() -> Result<()> {
    let schema = schema_file()?;
    cynic_codegen::register_schema("provisioner")
        .from_sdl_file(&schema)?
        .as_default()?;
    Ok(())
}

#[cfg(feature = "schema-from-backend")]
fn schema_file() -> Result<String> {
    let path = "target/schema.graphql";
    fs::create_dir_all("target")?;
    let schema = backend::graphql::create_schema(Default::default());
    fs::write(path, schema.sdl())?;
    Ok(path.into())
}

#[cfg(not(feature = "schema-from-backend"))]
fn schema_file() -> Result<String> {
    use anyhow::Context;
    println!("cargo::rerun-if-env-changed=PROVISIONER_SCHEMA");
    let path = std::env::var("PROVISIONER_SCHEMA").context(
        "without the feature schema-from-backend, PROVISIONER_SCHEMA names the schema file",
    )?;
    println!("cargo::rerun-if-changed={path}");
    fs::metadata(&path).with_context(|| format!("schema file {path}"))?;
    Ok(path)
}
