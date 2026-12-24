//! Development host, and the one of releases that bring .NET along: CoreCLR inside this process. `Mote.Host.dll` keeps each version of the game
//! in its own collectible load context, so code can be replaced while the game runs.

use crate::bridge::{engine_call, Bridge, EngineCall};
use netcorehost::hostfxr::Hostfxr;
use netcorehost::{pdcstr, pdcstring::PdCString};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type LoadFn = unsafe extern "system" fn(*const u8, i32, EngineCall, *mut u8, i32) -> i32;
type DispatchFn = unsafe extern "system" fn(i32, i32, *const u8, i32, *mut u8, i32) -> i32;
type UnloadFn = unsafe extern "system" fn(i32);

#[derive(Clone, Copy)]
struct Runtime {
    load: LoadFn,
    dispatch: DispatchFn,
    unload: UnloadFn,
}

/// One runtime per process; several games may live in it, each with its own handle.
fn runtime(host_dll: &Path, dotnet: Option<&Path>) -> Result<Runtime, String> {
    static RT: OnceLock<Result<Runtime, String>> = OnceLock::new();
    RT.get_or_init(|| start(host_dll, dotnet)).clone()
}

fn start(host_dll: &Path, dotnet: Option<&Path>) -> Result<Runtime, String> {
    let missing = |e: &dyn std::fmt::Display| match dotnet {
        Some(d) => format!("cannot start .NET from {}: {e}. A game consists of all files that were delivered together.", d.display()),
        None => format!("cannot start .NET: {e}. Install the .NET 10 SDK from https://dotnet.microsoft.com, or set DOTNET_ROOT to where it is."),
    };
    let path = |p: PathBuf| PdCString::from_os_str(p.as_os_str()).map_err(|e| format!("{}: {e}", p.display()));
    let fxr = crate::project::hostfxr(dotnet).and_then(|p| Hostfxr::load_from_path(p).map_err(|e| e.to_string())).map_err(|e| missing(&e))?;
    let config = path(host_dll.with_extension("runtimeconfig.json"))?;
    let ctx = match dotnet {
        Some(d) => fxr.initialize_for_runtime_config_with_dotnet_root(config, path(d.to_path_buf())?),
        None => fxr.initialize_for_runtime_config(config),
    };
    let ctx = ctx.map_err(|e| missing(&e))?;
    let loader = ctx.get_delegate_loader_for_assembly(path(host_dll.to_path_buf())?).map_err(|e| missing(&e))?;
    let ty = pdcstr!("Mote.Host.Loader, Mote.Host");
    let bad = |e: &dyn std::fmt::Display| format!("{} does not fit this engine: {e}", host_dll.display());
    let rt = Runtime {
        load: *loader.get_function_with_unmanaged_callers_only::<LoadFn>(ty, pdcstr!("Load")).map_err(|e| bad(&e))?,
        dispatch: *loader.get_function_with_unmanaged_callers_only::<DispatchFn>(ty, pdcstr!("Dispatch")).map_err(|e| bad(&e))?,
        unload: *loader.get_function_with_unmanaged_callers_only::<UnloadFn>(ty, pdcstr!("Unload")).map_err(|e| bad(&e))?,
    };
    // The runtime stays for the life of the process.
    std::mem::forget((loader, ctx, fxr));
    Ok(rt)
}

pub struct CoreClr {
    rt: Runtime,
    handle: Cell<i32>,
}

impl CoreClr {
    /// Load a game assembly made by [`crate::project::build`].
    pub fn load(assembly: &Path) -> Result<CoreClr, String> {
        crate::signals::make_room();
        let host = crate::project::sdk_binaries()?.join("Mote.Host.dll");
        let rt = runtime(&host, None)?;
        Ok(CoreClr { rt, handle: Cell::new(open(rt, assembly)?) })
    }

    /// The scripts of a release, with the runtime from the release's own folders, both made by
    /// [`crate::project::publish_bundled`]. A .NET that the player has installed is not used.
    pub fn bundled(scripts: &Path, dotnet: &Path) -> Result<CoreClr, String> {
        crate::signals::make_room();
        // .NET wants whole paths.
        let whole = |p: &Path| std::path::absolute(p).map_err(|e| format!("{}: {e}", p.display()));
        let (scripts, dotnet) = (whole(scripts)?, whole(dotnet)?);
        let host = scripts.join("Mote.Host.dll");
        let game = std::fs::read_dir(&scripts).map_err(|e| format!("{}: {e}", scripts.display()))?.flatten().find_map(|e| {
            let name = e.file_name().to_str()?.strip_suffix(".deps.json").filter(|n| *n != "Mote.Host")?.to_string();
            Some(scripts.join(name + ".dll"))
        });
        let game = game.ok_or_else(|| format!("{} holds no scripts", scripts.display()))?;
        let rt = runtime(&host, Some(&dotnet))?;
        Ok(CoreClr { rt, handle: Cell::new(open(rt, &game)?) })
    }
}

fn open(rt: Runtime, assembly: &Path) -> Result<i32, String> {
    let p = assembly.to_str().ok_or("the project path is not valid text")?;
    let mut err = vec![0u8; 8192];
    let h = unsafe { (rt.load)(p.as_ptr(), p.len() as i32, engine_call, err.as_mut_ptr(), err.len() as i32) };
    if h >= 0 {
        return Ok(h);
    }
    err.truncate((-h - 1) as usize);
    Err(format!("{}: {}", assembly.display(), String::from_utf8_lossy(&err)))
}

impl Bridge for CoreClr {
    unsafe fn dispatch(&self, op: i32, input: &[u8], out: *mut u8, cap: i32) -> i32 {
        crate::signals::make_room();
        unsafe { (self.rt.dispatch)(self.handle.get(), op, input.as_ptr(), input.len() as i32, out, cap) }
    }
    fn swap(&self, assembly: &Path) -> Result<(), String> {
        let new = open(self.rt, assembly)?;
        let old = self.handle.replace(new);
        unsafe { (self.rt.unload)(old) };
        Ok(())
    }
}

impl Drop for CoreClr {
    fn drop(&mut self) {
        unsafe { (self.rt.unload)(self.handle.get()) };
    }
}
