//! Does this computer run on its battery? Asked now and then, so that less can be drawn while it does.

/// False where it cannot be told, as on a computer without a battery.
pub fn now() -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "IOKit", kind = "framework")]
        unsafe extern "C" {
            fn IOPSGetTimeRemainingEstimate() -> f64;
        }
        // SAFETY: takes nothing and gives a number: seconds left, -1 on battery while they are not known yet, -2 with unlimited power.
        return unsafe { IOPSGetTimeRemainingEstimate() } > -1.5;
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct Status {
            line: u8,
            flag: u8,
            percent: u8,
            saver: u8,
            left: u32,
            full: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetSystemPowerStatus(to: *mut Status) -> i32;
        }
        let mut s = Status::default();
        // SAFETY: the system fills a structure of the layout that it documents. Line 0 is unplugged, 255 unknown.
        return unsafe { GetSystemPowerStatus(&mut s) } != 0 && s.line == 0;
    }
    #[cfg(target_os = "linux")]
    return linux(std::path::Path::new("/sys/class/power_supply"));
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    false
}

/// A battery of the computer itself, not of a mouse, is being emptied.
#[cfg(target_os = "linux")]
fn linux(dir: &std::path::Path) -> bool {
    let read = |d: &std::path::Path, f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default().trim().to_string();
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let d = e.path();
        read(&d, "type") == "Battery" && read(&d, "scope") != "Device" && read(&d, "status") == "Discharging"
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_battery_that_is_being_emptied() {
        let dir = std::env::temp_dir().join(format!("mote-battery-{}", std::process::id()));
        let put = |name: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(dir.join(name)).unwrap();
            files.iter().for_each(|(f, t)| std::fs::write(dir.join(name).join(f), format!("{t}\n")).unwrap());
        };
        assert!(!super::linux(&dir), "no such folder");
        put("AC", &[("type", "Mains"), ("online", "0")]);
        put("mouse", &[("type", "Battery"), ("scope", "Device"), ("status", "Discharging")]);
        put("BAT0", &[("type", "Battery"), ("status", "Charging")]);
        assert!(!super::linux(&dir));
        put("BAT0", &[("status", "Discharging")]);
        assert!(super::linux(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
