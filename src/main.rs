mod app;
mod ui;

use gpui::{
    App, Application, Bounds, KeyBinding, WindowBounds, WindowOptions, prelude::*, px, size,
};
use stateforge::{codegen, diagnostics, lang, model, presets, sim};

use crate::app::{
    AutoLayoutAction, CopySelection, DuplicateSelection, ExportCode, FindAction, FitView,
    LoadChart, NewBlankChart, OpenSettings, PasteSelection, QuitApp, RedoAction, ResetSim,
    SaveAsChart, SaveChart, StateForgeApp, StepBackSim, StepSim, ToggleDrawer, ToggleRunSim,
    UndoAction, ZoomIn, ZoomOut, build_app_menus,
};
use crate::ui::text_input::register_text_input_keybindings;

fn main() {
    Application::new().run(|cx: &mut App| {
        register_text_input_keybindings(cx);

        cx.on_action(|_: &QuitApp, cx| {
            cx.quit();
        });

        cx.bind_keys([
            KeyBinding::new("secondary-,", OpenSettings, None),
            KeyBinding::new("secondary-q", QuitApp, None),
            KeyBinding::new("secondary-n", NewBlankChart, None),
            KeyBinding::new("secondary-s", SaveChart, None),
            KeyBinding::new("shift-secondary-s", SaveAsChart, None),
            KeyBinding::new("secondary-o", LoadChart, None),
            KeyBinding::new("secondary-e", ExportCode, None),
            KeyBinding::new("secondary-z", UndoAction, Some("SfWorkspace && !SfTextInput")),
            KeyBinding::new("secondary-shift-z", RedoAction, Some("SfWorkspace && !SfTextInput")),
            #[cfg(not(target_os = "macos"))]
            KeyBinding::new("ctrl-y", RedoAction, Some("SfWorkspace && !SfTextInput")),
            KeyBinding::new("secondary-c", CopySelection, Some("SfWorkspace && !SfTextInput")),
            KeyBinding::new("secondary-v", PasteSelection, Some("SfWorkspace && !SfTextInput")),
            KeyBinding::new("secondary-d", DuplicateSelection, Some("SfWorkspace && !SfTextInput")),
            KeyBinding::new("secondary-0", FitView, None),
            KeyBinding::new("secondary-=", ZoomIn, None),
            KeyBinding::new("secondary--", ZoomOut, None),
            KeyBinding::new("secondary-j", ToggleDrawer, None),
            KeyBinding::new("secondary-f", FindAction, None),
            KeyBinding::new("shift-secondary-l", AutoLayoutAction, None),
            KeyBinding::new("secondary-t", ToggleRunSim, Some("SfKeymapMathWorks")),
            KeyBinding::new("f5", ToggleRunSim, Some("SfKeymapMathWorks")),
            KeyBinding::new("shift-secondary-t", ResetSim, Some("SfKeymapMathWorks")),
            KeyBinding::new("f10", StepSim, Some("SfKeymapMathWorks")),
            KeyBinding::new("f11", StepSim, Some("SfKeymapMathWorks")),
            KeyBinding::new("shift-f10", StepBackSim, Some("SfKeymapMathWorks")),
        ]);

        let initial_recent = stateforge::settings::AppSettings::load().recent_files;
        cx.set_menus(build_app_menus(&initial_recent));

        let bounds = Bounds::centered(None, size(px(1440.0), px(900.0)), cx);
        let main_window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: Some("StateForge".into()),
                        ..Default::default()
                    }),
                    focus: true,
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| StateForgeApp::new(window, cx)),
            )
            .unwrap();
        let main_window_id = main_window.window_id();

        cx.on_window_closed(move |cx| {
            if !cx.windows().iter().any(|w| w.window_id() == main_window_id) {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
