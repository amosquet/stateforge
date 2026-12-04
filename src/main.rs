mod app;
mod ui;

#[cfg(target_os = "macos")]
use gpui::SystemMenuType;
use gpui::{
    App, Application, Bounds, KeyBinding, Menu, MenuItem, WindowBounds, WindowOptions, prelude::*,
    px, size,
};
use stateforge::{codegen, diagnostics, lang, model, presets, sim};

use crate::app::{
    AlignLeftAction, AlignTopAction, AutoLayoutAction, CopySelection, DeleteSelectionAction,
    DuplicateSelection, ExportCode, ExportMermaid, ExportScxml, ExportSlx, ExportSvg, FindAction,
    FitView, ImportSlx, LoadChart, NewBlankChart, OpenSettings, PasteSelection, QuitApp,
    RedoAction, ResetSim, SaveAsChart, SaveChart, StateForgeApp, StepBackSim, StepSim,
    ToggleCoverage, ToggleDrawer, ToggleMinimap, ToggleRunSim, UndoAction, ZoomIn, ZoomOut,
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

        #[allow(unused_mut)]
        let mut file_items = vec![
            MenuItem::action("New Blank Chart", NewBlankChart),
            MenuItem::separator(),
            MenuItem::action("Open Chart...", LoadChart),
            MenuItem::action("Save Chart", SaveChart),
            MenuItem::action("Save Chart As...", SaveAsChart),
            MenuItem::separator(),
            MenuItem::action("Import Simulink .slx...", ImportSlx),
            MenuItem::action("Export Simulink .slx...", ExportSlx),
            MenuItem::action("Export SCXML...", ExportScxml),
            MenuItem::action("Export SVG Diagram...", ExportSvg),
            MenuItem::action("Export Mermaid...", ExportMermaid),
            MenuItem::action("Export Generated Code", ExportCode),
        ];
        #[cfg(not(target_os = "macos"))]
        {
            file_items.push(MenuItem::separator());
            file_items.push(MenuItem::action("Settings...", OpenSettings));
            file_items.push(MenuItem::action("Quit StateForge", QuitApp));
        }

        let mut menus = Vec::new();
        #[cfg(target_os = "macos")]
        menus.push(Menu {
            name: "StateForge".into(),
            items: vec![
                MenuItem::action("Settings...", OpenSettings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Quit StateForge", QuitApp),
            ],
        });
        menus.push(Menu {
            name: "File".into(),
            items: file_items,
        });
        menus.push(Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", UndoAction),
                MenuItem::action("Redo", RedoAction),
                MenuItem::separator(),
                MenuItem::action("Copy", CopySelection),
                MenuItem::action("Paste", PasteSelection),
                MenuItem::action("Duplicate State", DuplicateSelection),
                MenuItem::action("Delete Selection", DeleteSelectionAction),
                MenuItem::separator(),
                MenuItem::action("Align Selected Left", AlignLeftAction),
                MenuItem::action("Align Selected Top", AlignTopAction),
                MenuItem::separator(),
                MenuItem::action("Find / Quick-Jump...", FindAction),
                MenuItem::action("Auto-Layout Chart", AutoLayoutAction),
            ],
        });
        menus.push(Menu {
            name: "Simulation".into(),
            items: vec![
                MenuItem::action("Run / Pause", ToggleRunSim),
                MenuItem::action("Step Forward", StepSim),
                MenuItem::action("Step Back", StepBackSim),
                MenuItem::action("Reset", ResetSim),
                MenuItem::separator(),
                MenuItem::action("Toggle Coverage Highlighting", ToggleCoverage),
            ],
        });
        menus.push(Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Fit Chart to View", FitView),
                MenuItem::action("Zoom In", ZoomIn),
                MenuItem::action("Zoom Out", ZoomOut),
                MenuItem::separator(),
                MenuItem::action("Toggle Minimap", ToggleMinimap),
                MenuItem::action("Toggle Bottom Drawer", ToggleDrawer),
            ],
        });
        cx.set_menus(menus);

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
