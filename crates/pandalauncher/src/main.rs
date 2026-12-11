//! PandaLauncher: Slint shell for the launcher.
//!
//! Phase 2 reads and writes real instances on disk. There is still no network
//! access, no Java detection and no game launch.

use std::rc::Rc;

use launcher_core::instance::{Instance, DEFAULT_INSTANCE_NAME, DEFAULT_MINECRAFT_VERSION};
use launcher_core::paths::GamePaths;
use launcher_core::settings::SettingsStore;
use launcher_core::store::InstanceStore;
use launcher_core::theme::{Mode, Palette, Rgb, SEED};
use launcher_core::Error;
use slint::{ModelRc, VecModel};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;

    let paths = match GamePaths::from_default() {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("pandalauncher: could not find the game directory: {error}");
            GamePaths::new(std::env::temp_dir().join("pandalauncher"))
        }
    };
    let store = Rc::new(InstanceStore::new(paths.instances()));

    if let Err(error) = SettingsStore::new(paths.root()).load() {
        report(&error);
    }

    refresh(&ui, &store);
    apply_palette(&ui, Mode::Dark);

    {
        let weak = ui.as_weak();
        ui.on_theme_set(move |dark| {
            if let Some(ui) = weak.upgrade() {
                apply_palette(&ui, if dark { Mode::Dark } else { Mode::Light });
            }
        });
    }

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

    {
        let store = Rc::clone(&store);
        let weak = ui.as_weak();
        ui.on_create_instance(move || {
            let result = store.create(DEFAULT_INSTANCE_NAME, DEFAULT_MINECRAFT_VERSION);
            match result {
                Ok(_) => {
                    if let Some(ui) = weak.upgrade() {
                        refresh(&ui, &store);
                        ui.set_page(1);
                    }
                }
                Err(error) => report(&error),
            }
        });
    }

    {
        let store = Rc::clone(&store);
        let weak = ui.as_weak();
        ui.on_rename_instance(move |index, name| {
            let Some(id) = instance_id_at(&store, index) else {
                return;
            };
            match store.rename(&id, name.as_str()) {
                Ok(instance) => {
                    if let Some(ui) = weak.upgrade() {
                        refresh_selected(&ui, &store, &instance.id);
                    }
                }
                Err(error) => report(&error),
            }
        });
    }

    {
        let store = Rc::clone(&store);
        let weak = ui.as_weak();
        ui.on_duplicate_instance(move |index| {
            let Some(id) = instance_id_at(&store, index) else {
                return;
            };
            match store.duplicate(&id) {
                Ok(copy) => {
                    if let Some(ui) = weak.upgrade() {
                        refresh_selected(&ui, &store, &copy.id);
                    }
                }
                Err(error) => report(&error),
            }
        });
    }

    {
        let store = Rc::clone(&store);
        let weak = ui.as_weak();
        ui.on_delete_instance(move |index| {
            if let Some(ui) = weak.upgrade() {
                delete_at(&ui, &store, index);
            }
        });
    }

    {
        let store = Rc::clone(&store);
        let weak = ui.as_weak();
        ui.on_trash_instance(move |index| {
            if let Some(ui) = weak.upgrade() {
                delete_at(&ui, &store, index);
            }
        });
    }

    ui.run()
}

/// Log an error with a plain message. The UI keeps the last good model.
fn report(error: &Error) {
    eprintln!("pandalauncher: {error}");
}

/// Find an instance id by its position in the model.
fn instance_id_at(store: &InstanceStore, index: i32) -> Option<String> {
    let index = usize::try_from(index).ok()?;
    store
        .list()
        .ok()?
        .get(index)
        .map(|instance| instance.id.clone())
}

/// Move one instance to the trash, then show the Instances page.
fn delete_at(ui: &AppWindow, store: &InstanceStore, index: i32) {
    let Some(id) = instance_id_at(store, index) else {
        return;
    };
    match store.delete(&id) {
        Ok(()) => {
            refresh(ui, store);
            ui.set_page(1);
        }
        Err(error) => report(&error),
    }
}

fn refresh(ui: &AppWindow, store: &InstanceStore) {
    match store.list() {
        Ok(instances) => ui.set_instances(model(instances)),
        Err(error) => report(&error),
    }
}

/// Refresh the model, then select `id` so the open page keeps its instance.
fn refresh_selected(ui: &AppWindow, store: &InstanceStore, id: &str) {
    match store.list() {
        Ok(instances) => {
            if let Some(index) = instances.iter().position(|instance| instance.id == id) {
                ui.set_selected_index(i32::try_from(index).unwrap_or(0));
            }
            ui.set_instances(model(instances));
        }
        Err(error) => report(&error),
    }
}

fn model(instances: Vec<Instance>) -> ModelRc<InstanceItem> {
    ModelRc::new(VecModel::from(
        instances.iter().map(to_ui_item).collect::<Vec<_>>(),
    ))
}

fn to_ui_item(instance: &Instance) -> InstanceItem {
    InstanceItem {
        id: instance.id.as_str().into(),
        name: instance.name.as_str().into(),
        version_line: instance.version_line().into(),
        meta_line: instance.card_line().into(),
        monogram: instance.monogram().into(),
        loader: instance.loader.kind.label().into(),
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
