//! PandaLauncher: Slint shell for the launcher.
//!
//! Phase 1 is the window, the navigation and the theme. There is no game
//! logic here: no downloads, no Java, no login, no launch.

use launcher_core::instance::{placeholder_instances, Instance};
use launcher_core::theme::{Mode, Palette, Rgb, SEED};
use slint::{ModelRc, VecModel};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    ui.set_instances(ModelRc::new(VecModel::from(instance_items())));
    apply_palette(&ui, Mode::Dark);

    let weak = ui.as_weak();
    ui.on_theme_set(move |dark| {
        if let Some(ui) = weak.upgrade() {
            apply_palette(&ui, if dark { Mode::Dark } else { Mode::Light });
        }
    });

    // The window is frameless, so the title bar buttons live in the UI.
    {
        let weak = ui.as_weak();
        ui.on_window_minimize(move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_minimized(true);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_window_maximize(move || {
            if let Some(ui) = weak.upgrade() {
                let window = ui.window();
                window.set_maximized(!window.is_maximized());
            }
        });
    }
    ui.on_window_close(|| {
        let _ = slint::quit_event_loop();
    });

    ui.run()
}

/// Placeholders for the shell. `PANDALAUNCHER_EMPTY=1` shows the empty state.
fn instance_items() -> Vec<InstanceItem> {
    if std::env::var_os("PANDALAUNCHER_EMPTY").is_some() {
        return Vec::new();
    }
    placeholder_instances().iter().map(to_ui_item).collect()
}

fn to_ui_item(instance: &Instance) -> InstanceItem {
    InstanceItem {
        id: instance.id.as_str().into(),
        name: instance.name.as_str().into(),
        version_line: instance.version_line().into(),
        meta_line: instance.card_line().into(),
        monogram: instance.monogram().into(),
        loader: instance.loader.label().into(),
        version: instance.minecraft_version.as_str().into(),
    }
}

/// Copy a generated palette into the Slint `Tokens` global.
fn apply_palette(ui: &AppWindow, mode: Mode) {
    let palette = Palette::from_seed(SEED, mode);
    let tokens = ui.global::<Tokens>();

    tokens.set_dark(mode.is_dark());
    tokens.set_primary(color(palette.primary));
    tokens.set_on_primary(color(palette.on_primary));
    tokens.set_primary_container(color(palette.primary_container));
    tokens.set_on_primary_container(color(palette.on_primary_container));
    tokens.set_secondary(color(palette.secondary));
    tokens.set_on_secondary(color(palette.on_secondary));
    tokens.set_secondary_container(color(palette.secondary_container));
    tokens.set_on_secondary_container(color(palette.on_secondary_container));
    tokens.set_tertiary(color(palette.tertiary));
    tokens.set_on_tertiary(color(palette.on_tertiary));
    tokens.set_tertiary_container(color(palette.tertiary_container));
    tokens.set_on_tertiary_container(color(palette.on_tertiary_container));
    tokens.set_error(color(palette.error));
    tokens.set_on_error(color(palette.on_error));
    tokens.set_error_container(color(palette.error_container));
    tokens.set_on_error_container(color(palette.on_error_container));
    tokens.set_surface(color(palette.surface));
    tokens.set_on_surface(color(palette.on_surface));
    tokens.set_surface_variant(color(palette.surface_variant));
    tokens.set_on_surface_variant(color(palette.on_surface_variant));
    tokens.set_surface_container_lowest(color(palette.surface_container_lowest));
    tokens.set_surface_container_low(color(palette.surface_container_low));
    tokens.set_surface_container(color(palette.surface_container));
    tokens.set_surface_container_high(color(palette.surface_container_high));
    tokens.set_surface_container_highest(color(palette.surface_container_highest));
    tokens.set_outline(color(palette.outline));
    tokens.set_outline_variant(color(palette.outline_variant));
    tokens.set_inverse_surface(color(palette.inverse_surface));
    tokens.set_inverse_on_surface(color(palette.inverse_on_surface));
    tokens.set_inverse_primary(color(palette.inverse_primary));
    tokens.set_scrim(color(palette.scrim));
}

fn color(rgb: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(rgb.r, rgb.g, rgb.b)
}
