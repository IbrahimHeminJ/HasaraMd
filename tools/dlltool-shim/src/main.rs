//! Minimal stand-in for GNU `dlltool`, used by rustc to build import
//! libraries for `raw-dylib` crates on the windows-gnu target.
//!
//! Rust's bundled MinGW `dlltool.exe` needs an assembler (`as`) that rustup
//! does not ship, so this tool generates the import library in pure Rust
//! using the `implib` crate. It understands the arguments rustc passes:
//!   -d <file.def> -D <name.dll> -l <out.lib> -m <machine> [--temp-prefix <p>] ...

use implib::{Flavor, ImportLibrary, MachineType};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut def = None;
    let mut dll = None;
    let mut out = None;
    let mut machine = MachineType::AMD64;
    let mut i = 0;
    while i < args.len() {
        let next = args.get(i + 1).cloned();
        match args[i].as_str() {
            "-d" | "--input-def" => { def = next; i += 1; }
            "-l" | "--output-lib" => { out = next; i += 1; }
            "-m" | "--machine" => {
                machine = match next.as_deref() {
                    Some("i386") => MachineType::I386,
                    Some("arm64") | Some("aarch64") => MachineType::ARM64,
                    _ => MachineType::AMD64,
                };
                i += 1;
            }
            "-D" | "--dllname" => { dll = next; i += 1; }
            "--temp-prefix" => i += 1,
            _ => {}
        }
        i += 1;
    }
    let (Some(def), Some(out)) = (def, out) else {
        eprintln!("dlltool-shim: need -d <def> and -l <lib>");
        return ExitCode::from(2);
    };
    let text = match std::fs::read_to_string(&def) {
        Ok(t) => t,
        Err(e) => { eprintln!("dlltool-shim: cannot read {def}: {e}"); return ExitCode::from(1); }
    };
    // rustc passes the DLL name with -D and writes a .def without a LIBRARY line.
    let has_library = text.lines().any(|l| l.trim_start().to_ascii_uppercase().starts_with("LIBRARY"));
    let text = match (&dll, has_library) {
        (Some(name), false) => format!("LIBRARY \"{name}\"\n{text}"),
        _ => text,
    };
    let lib = match ImportLibrary::new(&text, machine, Flavor::Gnu) {
        Ok(l) => l,
        Err(e) => { eprintln!("dlltool-shim: bad def file {def}: {e:?}"); return ExitCode::from(1); }
    };
    // Unique internal symbols per generated library (dlltool's --temp-prefix role).
    let mut h = DefaultHasher::new();
    out.hash(&mut h);
    let lo = h.finish() as u128;
    text.hash(&mut h);
    let id = (lo << 64) | h.finish() as u128;
    let lib = lib.with_gnu_import_id(id);
    let mut file = match std::fs::File::create(&out) {
        Ok(f) => f,
        Err(e) => { eprintln!("dlltool-shim: cannot create {out}: {e}"); return ExitCode::from(1); }
    };
    if let Err(e) = lib.write_to(&mut file) {
        eprintln!("dlltool-shim: write failed: {e:?}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
