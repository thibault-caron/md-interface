//! Linux: load only the GPU driver of the screen.
//!
//! GPUI (`gpui-pre-wgpu`, same code as Zed) opens wgpu with Vulkan and
//! OpenGL and lists every GPU before picking the compositor's one. Listing
//! makes the Vulkan loader load every installed driver, and EGL every
//! vendor's OpenGL; the unused ones stay in memory (~140 MB on an Intel +
//! NVIDIA laptop) and the NVIDIA GPU may wake up. So, before GPUI starts,
//! two variables narrow this down:
//!
//! - `VK_LOADER_DRIVERS_SELECT`: only the Vulkan driver of the GPU that
//!   drives the screen (`boot_vga` in `/sys`), matched by the vendor's
//!   manifest file names;
//! - `__EGL_VENDOR_LIBRARY_FILENAMES`: no OpenGL vendor (OpenGL is only
//!   GPUI's fallback), and only when that Vulkan driver is installed.
//!
//! Nothing is changed if the user already chose a GPU or a driver
//! (`DRI_PRIME`, `prime-run`, `VK_*` variables, `ZED_DEVICE_ID`), or with
//! `"gpu_drivers": "all"` in the settings. Child processes don't inherit
//! the variables (`shared::process::command`). If the window can't open
//! with them (a broken driver), mdi restarts once without them
//! ([`retry_with_all_drivers`]).
//!
//! Upstream (zed-industries/gpui#138, Zed PRs #65755, #63346) only drops
//! OpenGL and software drivers: the other GPU's driver still loads, so
//! this stays useful after those land.

use std::path::{Path, PathBuf};

/// Set when the user picked a GPU or Vulkan drivers: leave everything alone.
const USER_CHOICE: &[&str] = &[
    "DRI_PRIME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "ZED_DEVICE_ID",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
];

/// Set on the restarted process: load every driver this time.
const RETRY: &str = "MDI_GPU_RETRY";

/// Set when the user picked OpenGL vendors: keep their choice.
const USER_EGL: &[&str] = &[
    "__EGL_VENDOR_LIBRARY_FILENAMES",
    "__EGL_VENDOR_LIBRARY_DIRS",
];

/// A vendor file that doesn't exist: EGL then finds no OpenGL driver.
const NO_EGL_VENDOR: &str = "/nonexistent/mdi-no-opengl.json";

/// Sets the variables. Call first thing in `main`, while the process has
/// only one thread (`set_var` is unsound once others may read the
/// environment).
pub fn keep_display_driver_only() {
    if std::env::var_os(RETRY).is_some() {
        // SAFETY: as below, no other thread yet.
        unsafe { std::env::remove_var(RETRY) };
        return;
    }
    let vars = plan(display_gpu_vendor(), &vulkan_manifests(), |var| {
        std::env::var_os(var).is_some()
    });
    for (var, value) in &vars {
        // SAFETY: called at the start of `main`, before any thread exists.
        unsafe { std::env::set_var(var, value) };
    }
    shared::process::set_by_app(vars.into_iter().map(|(var, _)| var).collect());
}

/// After the window failed to open: if the variables were set, replaces
/// this process with a new mdi without them (same arguments). Returns
/// only if there was nothing to retry or the restart failed.
pub fn retry_with_all_drivers(error: &anyhow::Error) {
    use std::os::unix::process::CommandExt as _;
    if shared::process::vars_of_app().is_empty() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    eprintln!(
        "mdi: window failed with the display GPU's driver only ({error:#}); restarting with all drivers"
    );
    let failed = shared::process::command(exe)
        .args(std::env::args_os().skip(1))
        .env(RETRY, "1")
        .exec();
    eprintln!("mdi: restart failed: {failed}");
}

/// The variables to set, from the screen GPU's PCI vendor id, the installed
/// Vulkan manifest file names, and which variables are already set.
fn plan(
    vendor: Option<u32>,
    manifests: &[String],
    is_set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, String)> {
    if USER_CHOICE.iter().any(|var| is_set(var)) {
        return Vec::new();
    }
    // Manifest names: intel_icd / intel_hasvk_icd, radeon_icd / amd_icd64
    // (AMDVLK), nvidia_icd / nouveau_icd (NVK).
    let names: &[&str] = match vendor {
        Some(0x8086) => &["intel"],
        Some(0x1002) => &["radeon", "amd"],
        Some(0x10de) => &["nvidia", "nouveau"],
        _ => return Vec::new(),
    };
    if !manifests
        .iter()
        .any(|m| names.iter().any(|n| m.contains(n)))
    {
        return Vec::new();
    }
    let globs = names.iter().map(|n| format!("*{n}*")).collect::<Vec<_>>();
    let mut vars = vec![("VK_LOADER_DRIVERS_SELECT", globs.join(","))];
    if !USER_EGL.iter().any(|var| is_set(var)) {
        vars.push(("__EGL_VENDOR_LIBRARY_FILENAMES", NO_EGL_VENDOR.into()));
    }
    vars
}

/// PCI vendor id of the GPU that drives the screen: the one the firmware
/// booted on (`boot_vga`), else the only GPU.
fn display_gpu_vendor() -> Option<u32> {
    let cards: Vec<PathBuf> = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.strip_prefix("card")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path().join("device"))
        .collect();
    let read = |card: &Path, file: &str| std::fs::read_to_string(card.join(file)).ok();
    let card = cards
        .iter()
        .find(|card| read(card, "boot_vga").is_some_and(|v| v.trim() == "1"))
        .or(if cards.len() == 1 {
            cards.first()
        } else {
            None
        })?;
    let vendor = read(card, "vendor")?;
    u32::from_str_radix(vendor.trim().trim_start_matches("0x"), 16).ok()
}

/// File names in the Vulkan loader's driver folders.
fn vulkan_manifests() -> Vec<String> {
    let env = |var: &str, default: &str| {
        std::env::var(var)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.into())
    };
    let home = env("HOME", "");
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in env("XDG_CONFIG_DIRS", "/etc/xdg").split(':') {
        dirs.push(Path::new(dir).join("vulkan/icd.d"));
    }
    dirs.push("/etc/vulkan/icd.d".into());
    dirs.push(
        Path::new(&env("XDG_DATA_HOME", &format!("{home}/.local/share"))).join("vulkan/icd.d"),
    );
    for dir in env("XDG_DATA_DIRS", "/usr/local/share:/usr/share").split(':') {
        dirs.push(Path::new(dir).join("vulkan/icd.d"));
    }
    dirs.iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifests() -> Vec<String> {
        [
            "intel_icd.x86_64.json",
            "intel_hasvk_icd.x86_64.json",
            "nvidia_icd.json",
        ]
        .map(String::from)
        .to_vec()
    }

    #[test]
    fn intel_screen_keeps_intel_vulkan_and_drops_opengl() {
        let vars = plan(Some(0x8086), &manifests(), |_| false);
        assert_eq!(
            vars,
            [
                ("VK_LOADER_DRIVERS_SELECT", "*intel*".to_string()),
                ("__EGL_VENDOR_LIBRARY_FILENAMES", NO_EGL_VENDOR.to_string()),
            ]
        );
    }

    #[test]
    fn user_choice_wins() {
        let vars = plan(Some(0x8086), &manifests(), |var| var == "DRI_PRIME");
        assert!(vars.is_empty());
        let vars = plan(Some(0x8086), &manifests(), |var| {
            var == "__EGL_VENDOR_LIBRARY_FILENAMES"
        });
        assert_eq!(vars.len(), 1, "keeps the user's OpenGL vendors");
    }

    #[test]
    fn nothing_without_a_matching_vulkan_driver() {
        assert!(plan(Some(0x1002), &manifests(), |_| false).is_empty());
        assert!(plan(Some(0x1234), &manifests(), |_| false).is_empty());
        assert!(plan(None, &manifests(), |_| false).is_empty());
    }

    #[test]
    fn amd_matches_mesa_and_amdvlk() {
        let vars = plan(Some(0x1002), &["radeon_icd.x86_64.json".into()], |_| false);
        assert_eq!(vars[0].1, "*radeon*,*amd*");
    }
}
