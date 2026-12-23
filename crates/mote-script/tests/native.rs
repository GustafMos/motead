//! Scripts compiled by NativeAOT, the way desktop games and consoles ship them.

mod common;
use common::*;
use mote_core::Value;
use mote_script::project::{host_rid, publish_native};
use mote_script::{CSharpHost, NativeLibrary};
use std::rc::Rc;

#[test]
fn scripts_run_as_machine_code() {
    let Some(dir) = project("native") else { return };
    let r = publish_native(&dir, &host_rid(), false).unwrap();
    if let Some(d) = r.diagnostics.iter().find(|d| d.message.contains("linker") || d.message.contains("runtime.linux")) {
        if !r.ok {
            eprintln!("SKIPPED: NativeAOT needs a C linker and its package: {}", d.message);
            return;
        }
    }
    assert!(r.ok, "{:#?}", r.diagnostics);
    println!("library: {} KB", std::fs::metadata(&r.assembly).unwrap().len() / 1024);
    let odd: Vec<_> = r.diagnostics.iter().filter(|d| d.code.starts_with("IL")).collect();
    assert!(odd.is_empty(), "code that needs reflection: {odd:#?}");

    // One library, one game after another.
    let host = || Rc::new(CSharpHost::new(NativeLibrary::load(&r.assembly).unwrap()).unwrap());
    rewind(&mut start(host(), Some(BAG)));
    speed(host(), "NativeAOT");
    let first = host();
    assert!(NativeLibrary::load(&r.assembly).is_err_and(|e| e.contains("one game per process")));
    let mut w = start(first, Some("[Node] Root\n  [Node] Bad\n    script = \"Faulty\"\n  [Node] W\n    script = \"Waiter\"\n"));
    let (bad, waiter) = (at(&w, "Bad"), at(&w, "W"));
    call(&mut w, waiter, "Run", &[]);
    steps(&mut w, 40);
    assert_eq!(field(&w, waiter, "Trace").as_list().len(), 3);
    let e = errors(&w).join("\n");
    assert!(e.contains("NullReferenceException in Faulty._Process"), "{e}");
    let e = w.call(bad, "Divide", &[Value::Int(1), Value::Int(0)]).unwrap_err();
    assert!(e.contains("DivideByZeroException in Faulty.Divide"), "{e}");
}

/// The console way: a static library linked into the executable. Slow, because it builds another
/// variant of the engine: `cargo test -p mote-script --test native -- --ignored`.
#[test]
#[ignore]
#[cfg(target_os = "linux")]
fn scripts_link_into_the_executable() {
    let Some(dir) = project("static") else { return };
    let r = publish_native(&dir, &host_rid(), true).unwrap();
    assert!(r.ok, "{:#?}", r.diagnostics);
    let packs = std::path::Path::new(&std::env::var("HOME").unwrap()).join(format!(".nuget/packages/microsoft.netcore.app.runtime.nativeaot.{}", host_rid()));
    let version = std::fs::read_dir(&packs).unwrap().flatten().map(|e| e.path()).max().unwrap();
    let lib = version.join(format!("runtimes/{}/native", host_rid()));
    let mut args = vec![lib.join("libbootstrapperdll.o").display().to_string(), r.assembly.display().to_string(), "-Wl,--start-group".into()];
    args.extend(["Runtime.WorkstationGC", "eventpipe-disabled", "Runtime.VxsortDisabled", "standalonegc-disabled", "aotminipal", "stdc++compat", "System.Native"].map(|l| lib.join(format!("lib{l}.a")).display().to_string()));
    args.extend(["-Wl,--end-group", "-lm", "-Wl,-z,nostart-stop-gc"].map(String::from));
    let mut c = std::process::Command::new(env!("CARGO"));
    c.args(["run", "-p", "mote-script", "--example", "static_test", "--no-default-features", "--features", "static", "--config"]);
    c.arg(format!("target.{}-unknown-linux-gnu.rustflags={:?}", std::env::consts::ARCH, args.iter().map(|a| format!("-Clink-arg={a}")).collect::<Vec<_>>()));
    // Build scripts and macros must not get these arguments, hence the explicit target.
    c.args(["--target", &format!("{}-unknown-linux-gnu", std::env::consts::ARCH)]);
    let out = c.arg("--target-dir").arg(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("static-target")).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("static scripts work"), "{}", String::from_utf8_lossy(&out.stderr));
}
