//! `ewe-conf` — the one writer of the one file. See the crate docs.

fn main() {
    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_default();
    let argv: Vec<String> = args.map(|a| ewe_conf::py::decode_surrogateescape(a.as_encoded_bytes())).collect();
    let env = ewe_conf::Env::from_process()
        .with_tool(ewe_conf::cli::invoked_path(&argv0))
        .with_exe(std::env::current_exe().ok());
    std::process::exit(ewe_conf::cli::main(&argv, &env));
}
