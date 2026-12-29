// Translate rustc's x64 import library command to the LLVM linker shipped with Rust.
// This keeps non-ASCII paths intact on standalone Windows GNU toolchains.
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let get = |flag: &str| &args[args.iter().position(|a| a == flag).unwrap()+1];
    let definition = std::fs::read_to_string(get("-d")).unwrap();
    let exports = definition.split_once("EXPORTS").unwrap().1;
    std::fs::write(get("-d"),format!("LIBRARY {}\nEXPORTS{}",get("-D"),exports)).unwrap();
    let status = std::process::Command::new(std::env::var_os("TIANMARK_LLD").unwrap())
        .args(["-flavor","link","/lib","/machine:x64"])
        .arg(format!("/def:{}",get("-d")))
        .arg(format!("/out:{}",get("-l")))
        .status().unwrap();
    std::process::exit(status.code().unwrap_or(1))
}
