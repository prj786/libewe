//! `ewe-theme`: see the crate docs and [`ewe_theme::cli`].

fn main() {
    let env = ewe_theme::cli::Env::from_process();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(ewe_theme::cli::run(&env, &argv));
}
