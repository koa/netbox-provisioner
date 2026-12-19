//! Scope: Printing the provisioner's GraphQL schema; nothing else.
//!
//! Prints the schema (SDL) the frontend's queries are checked against. The Nix build runs it
//! after the backend's tests (`flake.nix`) and gives the file to `frontend/build.rs`
//! (`PROVISIONER_SCHEMA`), so the frontend's build script needn't build the backend itself.
fn main() {
    print!(
        "{}",
        backend::graphql::create_schema(Default::default()).sdl()
    );
}
