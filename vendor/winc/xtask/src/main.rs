mod syntax;
fn root() -> std::path::PathBuf { std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().into() }
fn main() {
    match syntax::run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(true) => {},
        Ok(false) => std::process::exit(1),
        Err(error) => { eprintln!("{error}"); std::process::exit(1); }
    }
}
