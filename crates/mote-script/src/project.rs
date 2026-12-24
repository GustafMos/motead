//! Building game scripts with the .NET SDK.
//!
//! A project has `Game.csproj` (made from `csharp/template`) in its root. [`prepare`] writes
//! `.mote/Mote.props`, which tells it where the engine's C# files are; everything that is built
//! goes under `.mote/` as well. The engine's own assemblies are compiled once per version of
//! their sources, into `csharp/.build/<hash>` or the directory in `MOTE_CACHE`.
//!
//! A developer's release ([`Delivered`]) works without the SDK: it has .NET's runtime and
//! `csharp/Mote.Compiler` with it.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

/// One message of the C# compiler or of Mote's analyzer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Diagnostic {
    /// Relative to the project, with `/` separators. Empty for problems without a place.
    pub file: String,
    pub line: u32,
    pub column: u32,
    /// `CS1002`, `MOTE001`, ...
    pub code: String,
    pub message: String,
    pub error: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildResult {
    pub ok: bool,
    /// The game assembly, when `ok`.
    pub assembly: PathBuf,
    pub diagnostics: Vec<Diagnostic>,
}

// ------------------------------------------------------------ finding .NET and the C# files

/// Folder with `dotnet`: `DOTNET_ROOT`, `PATH`, or the usual places.
pub fn dotnet_root() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "dotnet.exe" } else { "dotnet" };
    let mut dirs: Vec<PathBuf> = std::env::var_os("DOTNET_ROOT").map(PathBuf::from).into_iter().collect();
    dirs.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths));
    for f in ["/etc/dotnet/install_location", "/etc/dotnet/install_location_x64", "/etc/dotnet/install_location_arm64"] {
        dirs.extend(std::fs::read_to_string(f).ok().map(|s| PathBuf::from(s.trim())));
    }
    dirs.extend(["/usr/lib/dotnet", "/usr/share/dotnet", "/usr/local/share/dotnet", "C:\\Program Files\\dotnet"].map(PathBuf::from));
    if let Some(h) = std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")) {
        dirs.push(Path::new(&h).join(".dotnet"));
    }
    // The entry on PATH is often a link into the real folder.
    dirs.into_iter().filter_map(|d| real_path(&d.join(exe)).ok()?.parent().map(Path::to_path_buf)).find(|d| d.join("host/fxr").is_dir())
}

const INSTALL: &str = "Install the .NET 10 SDK from https://dotnet.microsoft.com/download, or set DOTNET_ROOT to where it is.";

/// The library that starts the runtime, in its newest version, from this .NET or the installed one.
#[cfg(feature = "native")]
pub(crate) fn hostfxr(root: Option<&Path>) -> Result<PathBuf, String> {
    let root = root.map(Path::to_path_buf).or_else(dotnet_root).ok_or("no .NET found")?;
    let version = |p: &Path| -> Vec<u32> { p.file_name().unwrap_or_default().to_string_lossy().split(['.', '-']).map_while(|x| x.parse().ok()).collect() };
    let dir = std::fs::read_dir(root.join("host/fxr")).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).max_by_key(|p| version(p)).ok_or("host/fxr is empty")?;
    Ok(dir.join(if cfg!(windows) { "hostfxr.dll" } else if cfg!(target_os = "macos") { "libhostfxr.dylib" } else { "libhostfxr.so" }))
}

/// Folder with `Mote.Sdk`, `build` and `template`: `MOTE_CSHARP`, `csharp` next to the
/// executable, or the engine checkout this was compiled in.
pub fn csharp_dir() -> Result<PathBuf, String> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("MOTE_CSHARP").map(PathBuf::from).into_iter().collect();
    if let Some(d) = std::env::current_exe().ok().and_then(|e| real_path(&e).ok()?.parent().map(Path::to_path_buf)) {
        dirs.extend([d.join("csharp"), d.join("../csharp")]);
    }
    dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../csharp"));
    dirs.iter().find(|d| d.join("build/Game.props").is_file()).map(|d| plain(d)).ok_or_else(|| "the engine's `csharp` folder is missing; set MOTE_CSHARP to it".into())
}

/// Absolute path without links and `..`, and without the `\\?\` in front that Windows adds and
/// MSBuild does not accept. Use it instead of `canonicalize` for everything that reaches .NET.
pub fn real_path(p: &Path) -> std::io::Result<PathBuf> {
    let c = p.canonicalize()?;
    Ok(match c.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => c,
    })
}

/// [`real_path`], or the path as it is when it does not exist.
fn plain(p: &Path) -> PathBuf {
    real_path(p).unwrap_or_else(|_| p.to_path_buf())
}

fn dotnet(args: &[&str], dir: &Path) -> Result<(bool, String), String> {
    let root = dotnet_root().ok_or_else(|| format!("the .NET SDK is missing, which compiles C# scripts. {INSTALL}"))?;
    let out = Command::new(root.join(if cfg!(windows) { "dotnet.exe" } else { "dotnet" }))
        .args(args)
        .current_dir(dir)
        .env("DOTNET_CLI_UI_LANGUAGE", "en")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1")
        .env("DOTNET_ROOT", &root)
        .output()
        .map_err(|e| format!("cannot run dotnet: {e}"))?;
    Ok((out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
}

/// Folder with `Mote.Sdk.dll`, `Mote.Host.dll` and `Mote.Generators.dll`, built when needed.
pub fn sdk_binaries() -> Result<PathBuf, String> {
    let src = &csharp_dir()?;
    // An installed engine brings them along.
    let shipped = src.join("bin");
    if shipped.join("Mote.Sdk.dll").is_file() {
        return Ok(shipped);
    }
    engine_part(src, &["Mote.Sdk", "Mote.Generators", "Mote.Host"], "", &["build"], "Mote.Sdk.dll")
}

/// `Mote.Compiler` with everything it needs besides .NET's runtime, for the system `rid`.
fn compiler(rid: &str) -> Result<PathBuf, String> {
    engine_part(&csharp_dir()?, &["Mote.Compiler"], &format!("-{rid}"), &["publish", "-r", rid], "Mote.Compiler.dll")
}

/// Compile some of the engine's C# projects into a folder that is named after their sources.
/// `proof` is a file that a finished folder has.
fn engine_part(src: &Path, projects: &[&str], suffix: &str, command: &[&str], proof: &str) -> Result<PathBuf, String> {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut files = Vec::new();
    for d in projects {
        collect(&src.join(d), &mut files);
    }
    files.sort();
    for f in &files {
        let name = f.strip_prefix(src).unwrap_or(f).to_string_lossy().replace('\\', "/");
        for b in name.bytes().chain(std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?) {
            hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    let base = std::env::var_os("MOTE_CACHE").map(PathBuf::from).unwrap_or_else(|| src.join(".build"));
    let done = base.join(format!("{hash:016x}{suffix}"));
    if done.join(proof).is_file() {
        return Ok(done);
    }
    // One build per process, and each process builds aside and renames.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    if done.join(proof).is_file() {
        return Ok(done);
    }
    let tmp = base.join(format!("tmp-{}-{hash:016x}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    for p in projects {
        let project = src.join(p).join(format!("{p}.csproj"));
        let obj = format!("-p:BaseIntermediateOutputPath={}/", tmp.join("obj").join(p).display());
        let out = tmp.join("out");
        let (project, out) = (project.to_string_lossy(), out.to_string_lossy());
        let mut args = vec![command[0], &project, "-c", "Release", "-v:q", "-nologo", "-clp:NoSummary", &obj, "-o", &out];
        args.extend(&command[1..]);
        let (ok, text) = dotnet(&args, src)?;
        if !ok {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!("{p} does not compile:\n{text}"));
        }
    }
    if std::fs::rename(tmp.join("out"), &done).is_err() && !done.join(proof).is_file() {
        return Err(format!("cannot write {}", done.display()));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    // Older versions are of no use to this checkout; keep the ones another process may just have made.
    for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86_400);
        if old && e.path() != done {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    Ok(done)
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name();
        if p.is_dir() && name != "obj" && name != "bin" {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "cs" || x == "csproj") {
            out.push(p);
        }
    }
}

// ------------------------------------------------------------ projects

/// The C# project in a folder; `None` when the game has no scripts.
pub fn find_project(root: &Path) -> Result<Option<PathBuf>, String> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(root).map_err(|e| format!("{}: {e}", root.display()))?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "csproj")).collect();
    match found.len() {
        0 | 1 => Ok(found.pop()),
        _ => Err(format!("{} has several .csproj files; name one as `script.project` in mote.toml", root.display())),
    }
}

/// Write `.mote/Mote.props`, and `Game.csproj` when there is none. Editors and plain
/// `dotnet build` work from then on.
pub fn prepare(root: &Path) -> Result<PathBuf, String> {
    let write = |p: &Path, text: &str| -> Result<(), String> {
        if std::fs::read_to_string(p).is_ok_and(|t| t == text) {
            return Ok(());
        }
        std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))
    };
    let csharp = csharp_dir()?;
    let bin = sdk_binaries()?;
    let dir = root.join(".mote");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let esc = |p: &Path| p.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    write(
        &dir.join("Mote.props"),
        &format!(
            "<!-- Written by mote for this computer; do not edit or commit. -->\n<Project>\n  <PropertyGroup>\n    <MoteCSharp>{}</MoteCSharp>\n    <MoteBin>{}</MoteBin>\n  </PropertyGroup>\n</Project>\n",
            esc(&csharp), esc(&bin)
        ),
    )?;
    match find_project(root)? {
        Some(p) => Ok(p),
        None => {
            let p = root.join("Game.csproj");
            write(&p, &std::fs::read_to_string(csharp.join("template/Game.csproj")).map_err(|e| e.to_string())?)?;
            Ok(p)
        }
    }
}

/// Compile the scripts for CoreCLR. `Err` means that the build could not run at all; mistakes
/// in the scripts come back as diagnostics.
pub fn build(root: &Path) -> Result<BuildResult, String> {
    if let Some(d) = Delivered::here().filter(|d| d.compiler.is_dir()) {
        return d.build(root);
    }
    let project = prepare(root)?;
    // Each build gets its own output, because the running game may still hold the last one.
    let out = plain(root).join(".mote/bin/dev");
    run(root, &project, &["build", "-c", "Debug", "-o", &out.to_string_lossy()], out.join(assembly_name(&project)))
}

fn assembly_name(project: &Path) -> String {
    format!("{}.dll", project.file_stem().unwrap_or_default().to_string_lossy())
}

fn run(root: &Path, project: &Path, args: &[&str], result: PathBuf) -> Result<BuildResult, String> {
    let name = project.to_string_lossy();
    let mut all = vec![args[0], &name, "-v:q", "-nologo", "-clp:NoSummary", "-m:1", "-nodeReuse:false"];
    all.extend(&args[1..]);
    let (ok, text) = dotnet(&all, root)?;
    let mut diagnostics = parse(&text, &plain(root));
    if !ok && !diagnostics.iter().any(|d| d.error) {
        diagnostics.push(Diagnostic { file: String::new(), line: 0, column: 0, code: "BUILD".into(), message: text.trim().into(), error: true });
    }
    Ok(BuildResult { ok, assembly: result, diagnostics })
}

// ------------------------------------------------------------ without the SDK

/// A developer's release on this computer, made with `mote export --dev`: next to the program lie
///
/// ```text
/// project/    the game's files, open to change
/// scripts/    its scripts as they were at the export, with a file `delivered` that holds their mark
/// dotnet/     .NET's runtime
/// compiler/   Mote.Compiler, its options, and Mote.Generators.dll
/// ```
#[derive(Debug)]
pub struct Delivered {
    pub project: PathBuf,
    pub scripts: PathBuf,
    pub dotnet: PathBuf,
    pub compiler: PathBuf,
}

/// First argument that turns the program of a developer's release into the C# compiler, see [`compile`].
pub const COMPILE: &str = "--mote-compile";

impl Delivered {
    /// The one that this program belongs to.
    pub fn here() -> Option<&'static Delivered> {
        static HERE: std::sync::OnceLock<Option<Delivered>> = std::sync::OnceLock::new();
        HERE.get_or_init(|| Delivered::in_folder(real_path(&std::env::current_exe().ok()?).ok()?.parent()?)).as_ref()
    }

    fn in_folder(dir: &Path) -> Option<Delivered> {
        let project = dir.join("project");
        project.join("mote.toml").is_file().then(|| Delivered { project, scripts: dir.join("scripts"), dotnet: dir.join("dotnet"), compiler: dir.join("compiler") })
    }

    /// Like [`build`]. Scripts that nobody has changed need no compiler.
    fn build(&self, root: &Path) -> Result<BuildResult, String> {
        let fail = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
        let game = delivered_game(&self.scripts)?;
        if std::fs::read_to_string(self.scripts.join("delivered")).is_ok_and(|m| m == mark(root)) {
            return Ok(BuildResult { ok: true, assembly: self.scripts.join(game), diagnostics: vec![] });
        }
        let out = plain(root).join(".mote/bin/dev");
        std::fs::create_dir_all(&out).map_err(|e| fail(&out, e))?;
        for e in std::fs::read_dir(&self.scripts).map_err(|e| fail(&self.scripts, e))?.flatten() {
            let (name, to) = (e.file_name(), out.join(e.file_name()));
            if name != "delivered" && name != *game && !to.exists() {
                std::fs::copy(e.path(), &to).map_err(|e| fail(&to, e))?;
            }
        }
        let assembly = out.join(&game);
        let framework = hostfxr_version(&self.dotnet)?;
        let mut c = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        c.arg(COMPILE).args([&plain(root), &assembly, &self.compiler, &self.dotnet.join("shared/Microsoft.NETCore.App").join(framework), &self.scripts]);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        let o = c.output().map_err(|e| format!("the C# compiler does not start: {e}"))?;
        let mut diagnostics = parse(&String::from_utf8_lossy(&o.stdout), &plain(root));
        if !o.status.success() && !diagnostics.iter().any(|d| d.error) {
            let text = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            diagnostics.push(Diagnostic { file: String::new(), line: 0, column: 0, code: "BUILD".into(), message: text.trim().into(), error: true });
        }
        Ok(BuildResult { ok: o.status.success(), assembly, diagnostics })
    }
}

/// Say that `scripts`, made by [`publish_bundled`], are those of `project`.
pub fn deliver(scripts: &Path, project: &Path) -> Result<(), String> {
    let file = scripts.join("delivered");
    std::fs::write(&file, mark(project)).map_err(|e| format!("{}: {e}", file.display()))
}

/// File name of the game's assembly in a folder made by [`publish_bundled`].
pub(crate) fn delivered_game(scripts: &Path) -> Result<String, String> {
    let game = std::fs::read_dir(scripts).map_err(|e| format!("{}: {e}", scripts.display()))?.flatten().find_map(|e| {
        let name = e.file_name().to_str()?.strip_suffix(".deps.json").filter(|n| *n != "Mote.Host")?.to_string();
        Some(name + ".dll")
    });
    game.ok_or_else(|| format!("{} holds no scripts", scripts.display()))
}

fn hostfxr_version(dotnet: &Path) -> Result<PathBuf, String> {
    let dir = dotnet.join("host/fxr");
    let first = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().next();
    first.map(|e| e.file_name().into()).ok_or_else(|| format!("{} is empty", dir.display()))
}

/// What the scripts of a project say, as a short text that changes with them.
fn mark(root: &Path) -> String {
    let mut files = vec![];
    let mut dirs = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = dirs.pop() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if e.path().is_dir() {
                // The same as in Game.targets and Mote.Compiler.
                let other = prefix.is_empty() && ["bin", "obj", "dist", "playtests", "target"].contains(&&*name);
                if !other && !name.starts_with('.') && name != "node_modules" {
                    dirs.push((e.path(), format!("{prefix}{name}/")));
                }
            } else if name.ends_with(".cs") {
                files.push((format!("{prefix}{name}"), e.path()));
            }
        }
    }
    files.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (name, path) in files {
        for b in name.bytes().chain([0]).chain(std::fs::read(path).unwrap_or_default()).chain([0]) {
            hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Be the C# compiler: what the program does when its first argument is [`COMPILE`]. Returns its exit code.
#[cfg(feature = "native")]
pub fn compile(args: &[String]) -> Result<i32, String> {
    use netcorehost::pdcstring::PdCString;
    let d = Delivered::here().ok_or("this program came without a compiler")?;
    let text = |s: &std::ffi::OsStr| PdCString::from_os_str(s).map_err(|e| e.to_string());
    let args = args.iter().map(|a| text(a.as_ref())).collect::<Result<Vec<_>, _>>()?;
    let fxr = netcorehost::hostfxr::Hostfxr::load_from_path(hostfxr(Some(&d.dotnet))?).map_err(|e| e.to_string())?;
    let app = text(d.compiler.join("Mote.Compiler.dll").as_os_str())?;
    let context = fxr.initialize_for_dotnet_command_line_with_args_and_dotnet_root(app, args.iter(), text(d.dotnet.as_os_str())?).map_err(|e| e.to_string())?;
    Ok(context.run_app().value())
}

/// Lines such as `/game/Player.cs(12,9): error CS0103: The name ... [/game/Game.csproj]`.
fn parse(text: &str, root: &Path) -> Vec<Diagnostic> {
    let mut out: Vec<Diagnostic> = Vec::new();
    for line in text.lines() {
        let Some((at, error, rest)) = [(": error ", true), (": warning ", false)].iter().find_map(|(k, e)| line.split_once(k).map(|(a, b)| (a.trim(), *e, b))) else { continue };
        let Some((code, message)) = rest.split_once(": ") else { continue };
        let message = match message.rfind(" [") {
            Some(i) if message.ends_with(']') => &message[..i],
            _ => message,
        };
        let (file, line, column) = match at.strip_suffix(')').and_then(|a| a.rsplit_once('(')) {
            Some((f, pos)) => {
                let mut n = pos.split(',').map(|x| x.parse().unwrap_or(0));
                (f, n.next().unwrap_or(0), n.next().unwrap_or(0))
            }
            None => ("", 0, 0),
        };
        let file = Path::new(file).strip_prefix(root).map(|p| p.to_string_lossy().into_owned()).unwrap_or(file.into()).replace('\\', "/");
        let d = Diagnostic { file, line, column, code: code.trim().into(), message: message.trim().into(), error };
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out.sort_by_key(|d| !d.error);
    out
}

/// A build on another thread, so the game keeps running meanwhile.
pub struct BuildJob(mpsc::Receiver<Result<BuildResult, String>>);

pub fn start_build(root: &Path) -> BuildJob {
    let (tx, rx) = mpsc::channel();
    let root = root.to_path_buf();
    std::thread::spawn(move || tx.send(build(&root)));
    BuildJob(rx)
}

impl BuildJob {
    /// The result once it is there; `None` while the build runs, and after it was taken.
    pub fn poll(&self) -> Option<Result<BuildResult, String>> {
        self.0.try_recv().ok()
    }
    pub fn wait(self) -> Result<BuildResult, String> {
        self.0.recv().unwrap_or_else(|_| Err("the build stopped unexpectedly".into()))
    }
}

/// Target such as `linux-x64`, `win-x64` or `osx-arm64` for this computer.
pub fn host_rid() -> String {
    let os = if cfg!(windows) { "win" } else if cfg!(target_os = "macos") { "osx" } else { "linux" };
    format!("{os}-{}", if cfg!(target_arch = "aarch64") { "arm64" } else { "x64" })
}

/// Compile to machine code with NativeAOT for `rid`: a shared library for `NativeLibrary`, or
/// with `static_lib` a static one for consoles. NativeAOT cannot compile for another
/// operating system. The result is in `.mote/bin/native-<rid>`.
pub fn publish_native(root: &Path, rid: &str, static_lib: bool) -> Result<BuildResult, String> {
    let project = prepare(root)?;
    let out = plain(root).join(format!(".mote/bin/native-{rid}{}", if static_lib { "-static" } else { "" }));
    let kind = if static_lib { "-p:NativeLib=Static" } else { "-p:NativeLib=Shared" };
    let ext = match (static_lib, rid.split('-').next().unwrap_or("")) {
        (false, "win") => "dll",
        (false, "osx") => "dylib",
        (false, _) => "so",
        (true, "win") => "lib",
        (true, _) => "a",
    };
    let file = out.join(project.file_stem().unwrap_or_default()).with_extension(ext);
    run(root, &project, &["publish", "-c", "Release", "-r", rid, "-p:MoteTarget=native", kind, "-o", &out.to_string_lossy()], file)
}

/// Compile for a desktop system that need not be this one, `rid` being `win-x64` for example, and
/// fetch .NET's runtime for it. `scripts` and `dotnet` in the result's folder both belong next to the
/// game, see [`crate::CoreClr::bundled`]. Larger than [`publish_native`], and quick to start all the same,
/// because the scripts hold machine code already.
/// With `open` the scripts can be changed there: `compiler` comes along, see [`Delivered`].
pub fn publish_bundled(root: &Path, rid: &str, open: bool) -> Result<BuildResult, String> {
    let project = prepare(root)?;
    let base = plain(root).join(format!(".mote/bin/bundled-{rid}"));
    let _ = std::fs::remove_dir_all(&base);
    let out = base.join("scripts");
    let r = run(root, &project, &["publish", "-c", "Release", "-r", rid, "-p:MoteTarget=bundled", &format!("-p:MoteCompiler={open}"), "-o", &out.to_string_lossy()], base.clone())?;
    if !r.ok {
        return Ok(r);
    }
    let sdk = sdk_binaries()?;
    let read = |f: &str| std::fs::read(sdk.join(f)).map_err(|e| format!("{}: {e}", sdk.join(f).display()));
    let config = "Mote.Host.runtimeconfig.json";
    let mut settings: serde_json::Value = serde_json::from_slice(&read(config)?).map_err(|e| format!("{config}: {e}"))?;
    settings["runtimeOptions"]["configProperties"]["Mote.Release"] = (!open).into();
    for (name, data) in [("Mote.Host.dll", read("Mote.Host.dll")?), (config, settings.to_string().into_bytes())] {
        std::fs::write(out.join(name), data).map_err(|e| format!("{}: {e}", out.join(name).display()))?;
    }
    if open {
        let (from, to) = (compiler(rid)?, base.join("compiler"));
        let mut files: Vec<PathBuf> = std::fs::read_dir(&from).map_err(|e| format!("{}: {e}", from.display()))?.flatten().map(|e| e.path()).collect();
        files.push(sdk.join("Mote.Generators.dll"));
        for f in files {
            let to = to.join(f.file_name().unwrap_or_default());
            std::fs::copy(&f, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        }
    }
    Ok(r)
}

/// Compile for browsers. `.mote/bin/web/wwwroot/_framework` then goes next to the page as
/// `_framework`, and `csharp/web/mote-script.js` next to the page script. `aot` compiles to
/// wasm code: several times faster scripts, a larger download and a build of minutes; it needs
/// `dotnet workload install wasm-tools`.
pub fn publish_web(root: &Path, aot: bool) -> Result<BuildResult, String> {
    let project = prepare(root)?;
    let out = plain(root).join(".mote/bin/web");
    let _ = std::fs::remove_dir_all(&out);
    let aot = format!("-p:RunAOTCompilation={aot}");
    run(root, &project, &["publish", "-c", "Release", "-p:MoteTarget=web", &aot, "-o", &out.to_string_lossy()], out.join("wwwroot/_framework"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiler_output_becomes_diagnostics() {
        let text = "/g/scripts/A.cs(3,14): error CS0246: The type 'X [a]' is missing [/g/Game.csproj]\n/g/scripts/A.cs(3,14): error CS0246: The type 'X [a]' is missing [/g/Game.csproj]\n/g/B.cs(1,1): warning MOTE101: use GD.Randf [/g/Game.csproj]\nCSC : error CS5001: no Main [/g/Game.csproj]\n";
        let d = parse(text, Path::new("/g"));
        assert_eq!(d.len(), 3);
        assert_eq!((d[0].file.as_str(), d[0].line, d[0].column, d[0].code.as_str(), d[0].error), ("scripts/A.cs", 3, 14, "CS0246", true));
        assert_eq!(d[0].message, "The type 'X [a]' is missing");
        assert_eq!((d[1].file.as_str(), d[1].code.as_str()), ("", "CS5001"));
        assert!(!d[2].error);
    }
}
