pub mod codegen;
pub mod diagnostics;
pub mod export;
pub mod harness;
pub mod history;
pub mod lang;
pub mod model;
pub mod params;
pub mod presets;
pub mod settings;
pub mod sim;

#[cfg(test)]
mod tests {
    use crate::codegen::{generate_c, generate_rust};
    use crate::diagnostics::{Severity, analyze_chart};
    use crate::lang::{parse_state_actions, parse_transition_label};
    use crate::model::{Chart, DataType, Decomposition, Endpoint, Rect, StateNode, Symbol, SymbolScope, Transition, Value, Vec2};
    use crate::presets::{
        all_presets, auto_transmission, bms_fault_manager, hvac_thermostat, traffic_light,
    };
    use crate::settings::{AppSettings, DefaultCodeLang, ThemeMode};
    use crate::sim::SimState;

    #[test]
    fn parse_transition_labels_and_actions() {
        let p1 = parse_transition_label("PED_REQ [night_mode == 0] {count++} / {timer = 0;}")
            .expect("should parse full label");
        assert_eq!(p1.event.as_deref(), Some("PED_REQ"));
        assert!(p1.condition.is_some());
        assert_eq!(p1.condition_action.len(), 1);
        assert_eq!(p1.transition_action.len(), 1);

        let p2 = parse_transition_label("after(3, tick)").expect("should parse bare temporal");
        assert!(p2.event.is_none());
        assert!(p2.condition.is_some());

        let p3 = parse_transition_label("[speed > 40 && throttle > 20] / send(UP)")
            .expect("should parse condition + send");
        assert!(p3.condition.is_some());
        assert_eq!(p3.transition_action.len(), 1);

        let act = parse_state_actions(
            "entry: heater = true;\nfan = 1;\nduring: temp += 0.5;\nexit: heater = false;\non PED_BTN: ped = true;",
        )
        .expect("should parse state actions");
        assert_eq!(act.entry.len(), 2);
        assert_eq!(act.during.len(), 1);
        assert_eq!(act.exit.len(), 1);
        assert_eq!(act.on_event.len(), 1);
    }

    #[test]
    fn hvac_history_and_truth_table() {
        let chart = hvac_thermostat();
        let mut sim = SimState::default();
        sim.init(&chart);

        let standby = chart.state_by_name("Standby").unwrap().id;
        let active = chart.state_by_name("Active").unwrap().id;
        let idle = chart.state_by_name("Idle").unwrap().id;
        let heating = chart.state_by_name("Heating").unwrap().id;

        assert!(sim.active_states.contains(&standby));

        // Power on -> Active -> Idle
        sim.step(&chart, Some("POWER"));
        assert!(sim.active_states.contains(&active));
        assert!(sim.active_states.contains(&idle));

        // Lower temp -> Heating
        sim.vars.insert("temp".to_string(), Value::Float(18.0));
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&heating));
        assert_eq!(sim.vars.get("heater"), Some(&Value::Bool(true)));
        // Next step executes Active's during: FanSpeedTable() while Heating is active
        sim.step(&chart, None);
        assert_eq!(sim.vars.get("fan_speed"), Some(&Value::Int(3)));

        // Power off -> Standby (records history of Active = Heating)
        sim.step(&chart, Some("POWER"));
        assert!(sim.active_states.contains(&standby));
        assert!(!sim.active_states.contains(&active));

        // Power on -> resumes Heating via History junction!
        sim.step(&chart, Some("POWER"));
        assert!(sim.active_states.contains(&active));
        assert!(sim.active_states.contains(&heating));
    }

    #[test]
    fn auto_transmission_parallel_and_broadcast() {
        let chart = auto_transmission();
        let mut sim = SimState::default();
        sim.init(&chart);

        let first = chart.state_by_name("First").unwrap().id;
        let second = chart.state_by_name("Second").unwrap().id;
        let steady = chart.state_by_name("Steady").unwrap().id;
        let upshifting = chart.state_by_name("Upshifting").unwrap().id;

        assert!(sim.active_states.contains(&first));
        assert!(sim.active_states.contains(&steady));

        // Raise speed above up_thresh (27.5)
        sim.vars.insert("speed".to_string(), Value::Float(45.0));
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&upshifting));

        // Tick 1 in Upshifting
        sim.step(&chart, None);
        // Tick 2 in Upshifting -> after(2, tick) fires / send(UP) -> First -> Second
        sim.step(&chart, None);
        assert!(
            sim.active_states.contains(&second),
            "trace: {:?}",
            sim.trace.iter().map(|t| &t.message).collect::<Vec<_>>()
        );
        assert_eq!(sim.vars.get("gear"), Some(&Value::Int(2)));
    }

    #[test]
    fn traffic_light_junction_branching() {
        let chart = traffic_light();
        let mut sim = SimState::default();
        sim.init(&chart);

        let flashing = chart.state_by_name("FlashingRed").unwrap().id;
        sim.vars.insert("night_mode".to_string(), Value::Bool(true));

        // Green (3 ticks) -> Yellow (1 tick) -> Red (3 ticks) -> Junction -> FlashingRed
        for _ in 0..10 {
            sim.step(&chart, None);
            if sim.active_states.contains(&flashing) {
                break;
            }
        }
        assert!(sim.active_states.contains(&flashing));
    }

    #[test]
    fn bms_parallel_fault_trip() {
        let chart = bms_fault_manager();
        let mut sim = SimState::default();
        sim.init(&chart);

        let charging = chart.state_by_name("Charging").unwrap().id;
        let shutdown = chart.state_by_name("SafeShutdown").unwrap().id;
        let critical = chart.state_by_name("Critical").unwrap().id;

        sim.step(&chart, None);
        assert!(sim.active_states.contains(&charging));

        // Overheat -> Warning -> Critical (entry: send(FAULT_TRIP)) -> SafeShutdown
        sim.vars.insert("cell_temp".to_string(), Value::Float(65.0));
        sim.step(&chart, None); // Normal -> Warning
        sim.step(&chart, None); // Warning -> Critical -> broadcast FAULT_TRIP -> SafeShutdown
        assert!(sim.active_states.contains(&critical));
        assert!(sim.active_states.contains(&shutdown));
        assert_eq!(sim.vars.get("contactor_closed"), Some(&Value::Bool(false)));
    }

    #[test]
    fn presets_diagnostics_codegen_and_json_roundtrip() {
        for preset in all_presets() {
            let diags = analyze_chart(&preset);
            let errors: Vec<_> = diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .collect();
            assert!(
                errors.is_empty(),
                "Preset '{}' had diagnostic errors: {:?}",
                preset.name,
                errors
            );

            let c_code = generate_c(&preset);
            assert!(c_code.contains(&format!("{}_step", preset.name)));
            let rs_code = generate_rust(&preset);
            assert!(rs_code.contains(&format!("pub struct {}", preset.name)));

            let json = serde_json::to_string(&preset).expect("serialize preset");
            let decoded: Chart = serde_json::from_str(&json).expect("deserialize preset");
            assert_eq!(decoded.name, preset.name);
            assert_eq!(decoded.states.len(), preset.states.len());
            assert_eq!(decoded.transitions.len(), preset.transitions.len());
        }
    }

    #[test]
    fn settings_persistence_roundtrip() {
        use crate::settings::{
            KeymapPreset, ShortcutAction, canonicalize_binding, default_settings_path,
            display_keystroke, primary_mod_label,
        };

        let mut settings = AppSettings::default();
        assert_eq!(ThemeMode::default(), ThemeMode::System);
        assert_eq!(settings.theme, ThemeMode::System);
        assert_eq!(settings.keymap, KeymapPreset::Default);
        assert!(!default_settings_path().as_os_str().is_empty());
        assert_eq!(
            display_keystroke("shift-primary-t"),
            format!("Shift+{}+T", primary_mod_label())
        );
        if cfg!(target_os = "macos") {
            assert_eq!(canonicalize_binding("shift-cmd-t"), "shift-primary-t");
        } else {
            assert_eq!(canonicalize_binding("shift-ctrl-t"), "shift-primary-t");
        }
        assert!(!settings.effective_space_pan());
        assert!(!settings.effective_right_drag_duplicate());
        assert!(!settings.effective_esc_exits_subchart());

        settings.keymap = KeymapPreset::MathWorks;
        assert!(settings.effective_space_pan());
        assert!(settings.effective_right_drag_duplicate());
        assert!(settings.effective_esc_exits_subchart());

        settings.theme = ThemeMode::Light;
        settings.keymap = KeymapPreset::Custom;
        settings.custom_keymap.set(ShortcutAction::AddState, "shift-s".to_string());
        settings.custom_keymap.space_pan = true;
        assert!(settings.effective_space_pan());
        assert!(!settings.effective_right_drag_duplicate());
        assert_eq!(display_keystroke(settings.custom_keymap.get(ShortcutAction::AddState)), "Shift+S");
        assert_eq!(display_keystroke(""), "Unbound");
        settings.dt_sec = 0.25;
        settings.grid_size = 40.0;
        settings.default_code_lang = DefaultCodeLang::Rust;
        settings.max_event_broadcasts = 12;
        settings.max_trace_entries = 250;
        settings.max_scope_samples = 150;

        let path = std::env::temp_dir().join(format!(
            "stateforge_test_settings_{}.json",
            std::process::id()
        ));
        settings.save_to(&path).expect("save settings");
        let loaded = AppSettings::load_from(&path);
        assert_eq!(loaded, settings);
        assert_eq!(loaded.keymap, KeymapPreset::Custom);
        assert_eq!(loaded.custom_keymap.add_state, "shift-s");

        let imported = AppSettings::import_from(&path).expect("import valid settings");
        assert_eq!(imported, settings);

        std::fs::write(&path, "{not valid json").expect("write bad json");
        assert!(AppSettings::import_from(&path).is_err());

        std::fs::remove_file(&path).expect("remove temp settings file");

        let legacy: AppSettings = serde_json::from_str(r#"{"theme":"Dark"}"#).expect("legacy json");
        assert_eq!(legacy.theme, ThemeMode::Dark);
        assert_eq!(legacy.keymap, KeymapPreset::Default);
        assert_eq!(legacy.custom_keymap.add_state, "s");

        let light_json: AppSettings =
            serde_json::from_str(r#"{"theme":"Light"}"#).expect("light json");
        assert_eq!(light_json.theme, ThemeMode::Light);

        let system_json: AppSettings =
            serde_json::from_str(r#"{"theme":"System"}"#).expect("system json");
        assert_eq!(system_json.theme, ThemeMode::System);

        let empty_json: AppSettings = serde_json::from_str(r#"{}"#).expect("empty json");
        assert_eq!(empty_json.theme, ThemeMode::System);

        let mut sim = SimState::default();
        sim.apply_settings(&loaded);
        assert!((sim.dt - 0.25).abs() < 1e-9);
        assert_eq!(sim.max_event_broadcasts, 12);
        assert_eq!(sim.max_trace_entries, 250);
        assert_eq!(sim.max_scope_samples, 150);
    }

    #[test]
    fn breakpoints_and_has_changed() {
        let mut chart = Chart::blank();
        let idle = chart.alloc_id();
        chart.states.push(StateNode {
            id: idle,
            name: "Idle".to_string(),
            parent: None,
            rect: Rect::new(100.0, 100.0, 160.0, 90.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.symbols.push(Symbol {
            name: "enable".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        let target_id = chart.duplicate_state(idle).expect("duplicate state");
        chart
            .state_mut(target_id)
            .expect("target state")
            .breakpoint = true;
        let tr_id = chart.alloc_id();
        chart.transitions.push(Transition {
            id: tr_id,
            source: Some(Endpoint::State(idle)),
            target: Endpoint::State(target_id),
            label: "[hasChanged(enable)]".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });

        let mut sim = SimState::default();
        sim.init(&chart);
        assert!(sim.active_states.contains(&idle));
        assert_eq!(sim.hit_breakpoint, None);

        // Step without changing `enable`: hasChanged(enable) is false
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&idle));
        assert!(!sim.active_states.contains(&target_id));
        assert_eq!(sim.hit_breakpoint, None);

        // Toggle `enable`: hasChanged(enable) becomes true and hits breakpoint
        sim.vars.insert("enable".to_string(), Value::Bool(true));
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&target_id));
        assert_eq!(sim.hit_breakpoint, Some(crate::sim::BreakpointHit::StateEntry(target_id)));
    }

    #[test]
    fn truth_table_completeness_and_blank_duplicate() {
        let hvac = hvac_thermostat();
        assert_eq!(hvac.truth_tables[0].check_completeness(), Some((8, 8)));

        let blank = Chart::blank();
        assert!(blank.states.is_empty());
        assert!(blank.transitions.is_empty());

        let mut chart = hvac_thermostat();
        let standby = chart.state_by_name("Standby").expect("Standby state").id;
        let count_before = chart.states.len();
        let dup = chart.duplicate_state(standby).expect("duplicate state");
        assert_eq!(chart.states.len(), count_before + 1);
        assert_eq!(chart.state(dup).expect("duplicated state").name, "Standby_copy");

        let mut sim = SimState::default();
        sim.init(&chart);
        sim.step(&chart, None);
        let csv = sim.export_signals_csv(&chart);
        let lines: Vec<&str> = csv.lines().collect();
        assert!(lines.len() >= 3);
        assert!(lines[0].starts_with("tick,time,temp,setpoint"));
    }

    #[test]
    fn parallel_codegen_c_and_rust() {
        let trans = auto_transmission();
        let c_code = generate_c(&trans);
        assert!(c_code.contains("active_gearselection"));
        assert!(c_code.contains("active_shiftlogic"));

        let rs_code = generate_rust(&trans);
        assert!(rs_code.contains("active_gearselection"));
        assert!(rs_code.contains("active_shiftlogic"));

        let hvac_rs = generate_rust(&hvac_thermostat());
        assert!(hvac_rs.contains("fn FanSpeedTable"));
    }

    #[test]
    fn adversarial_lang_and_diagnostics_fixes() {
        use crate::lang::{eval_expr, parse_expr, parse_state_actions, parse_stmts, split_transition_label_parts};
        use crate::model::{JunctionKind, JunctionNode, TruthTable, TtAction, TtCell, TtCondition, TtDecision};

        // C2: clamp with inverted bounds & NaN, plus i64::MIN % -1
        let mut chart = Chart::blank();
        chart.symbols.push(Symbol {
            name: "x".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Float,
            initial_value: Value::Float(5.0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        let sim = SimState::default();
        assert!(sim.eval_condition_preview(&chart, "clamp(15, 10, 0) == 10").unwrap());
        assert!(sim.eval_condition_preview(&chart, "clamp(0, 10, 20) == 10").unwrap());
        assert!(sim.eval_condition_preview(&chart, "(-9223372036854775807 - 1) % -1 == 0").unwrap());

        // L4: scientific notation, NaN != NaN, combined entry, during:
        let sci = parse_expr("1.5e-2 + 2e2").unwrap();
        let _ = (eval_expr, sci);
        assert!(sim.eval_condition_preview(&chart, "1.5e-2 > 0.01 && 1.5e-2 < 0.02").unwrap());
        let acts = parse_state_actions("entry, during: x = 1;").unwrap();
        assert_eq!(acts.entry.len(), 1);
        assert_eq!(acts.during.len(), 1);

        // H9: non-identifier temporal unit rejected at eval time
        assert!(sim.eval_condition_preview(&chart, "after(3, 123)").is_err());

        // M7: split_transition_label_parts preserves / inside condition and action
        let (ev, cond, cact, tact) = split_transition_label_parts("GO [a / b > 1] {c++} / {y = x / 2}");
        assert_eq!(ev.as_deref(), Some("GO"));
        assert_eq!(cond.as_deref(), Some("a / b > 1"));
        assert_eq!(cact.as_deref(), Some("c++"));
        assert_eq!(tact.as_deref(), Some("y = x / 2"));

        // L1: diagnostics catches unknown function, in(Bad), incomplete TT, shadowed transition, outgoing from H
        let s1 = chart.alloc_id();
        let s2 = chart.alloc_id();
        let hj = chart.alloc_id();
        chart.states.push(StateNode {
            id: s1,
            name: "S1".to_string(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s2,
            name: "S2".to_string(),
            parent: None,
            rect: Rect::new(200.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.junctions.push(JunctionNode {
            id: hj,
            parent: Some(s1),
            pos: Vec2::new(20.0, 20.0),
            kind: JunctionKind::History,
        });
        let t1 = chart.alloc_id();
        let t2 = chart.alloc_id();
        let t3 = chart.alloc_id();
        chart.transitions.push(Transition {
            id: t1,
            source: Some(Endpoint::State(s1)),
            target: Endpoint::State(s2),
            label: "".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t2,
            source: Some(Endpoint::State(s1)),
            target: Endpoint::State(s2),
            label: "[bogus_fn(x) && in(NoSuchState)]".to_string(),
            priority: 2,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t3,
            source: Some(Endpoint::Junction(hj)),
            target: Endpoint::State(s2),
            label: "".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let tt_id = chart.alloc_id();
        chart.truth_tables.push(TruthTable {
            id: tt_id,
            name: "PartialTT".to_string(),
            description: String::new(),
            conditions: vec![TtCondition {
                description: "c1".to_string(),
                expression: "x > 0".to_string(),
            }],
            decisions: vec![TtDecision {
                cells: vec![TtCell::True],
                action_index: 0,
            }],
            actions: vec![TtAction {
                description: "a1".to_string(),
                statements: "x = 1;".to_string(),
            }],
        });
        let _ = parse_stmts("x = 1;");
        let diags = analyze_chart(&chart);
        let msgs: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("shadows")));
        assert!(msgs.iter().any(|m| m.contains("bogus_fn")));
        assert!(msgs.iter().any(|m| m.contains("NoSuchState")));
        assert!(msgs.iter().any(|m| m.contains("History junction")));
        assert!(msgs.iter().any(|m| m.contains("incomplete")));
    }

    #[test]
    fn adversarial_sim_semantics_and_sanitize() {
        use crate::model::{JunctionKind, JunctionNode};

        // H1 & H2: junction cond_action executes before downstream guard; terminating junction skips trans_action
        let mut chart = Chart::blank();
        chart.symbols.push(Symbol {
            name: "x".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(5),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "y".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        let s1 = chart.alloc_id();
        let s2 = chart.alloc_id();
        let j1 = chart.alloc_id();
        let j_term = chart.alloc_id();
        chart.states.push(StateNode {
            id: s1,
            name: "S1".to_string(),
            parent: None,
            rect: Rect::new(0.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s2,
            name: "S2".to_string(),
            parent: None,
            rect: Rect::new(200.0, 0.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.junctions.push(JunctionNode {
            id: j1,
            parent: None,
            pos: Vec2::new(140.0, 40.0),
            kind: JunctionKind::Connective,
        });
        chart.junctions.push(JunctionNode {
            id: j_term,
            parent: None,
            pos: Vec2::new(140.0, 100.0),
            kind: JunctionKind::Connective,
        });
        let td = chart.alloc_id();
        let t1 = chart.alloc_id();
        let t2 = chart.alloc_id();
        let t_term = chart.alloc_id();
        chart.transitions.push(Transition {
            id: td,
            source: None,
            target: Endpoint::State(s1),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t1,
            source: Some(Endpoint::State(s1)),
            target: Endpoint::Junction(j1),
            label: "[x == 5] {x = 12}".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t2,
            source: Some(Endpoint::Junction(j1)),
            target: Endpoint::State(s2),
            label: "[x > 10]".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t_term,
            source: Some(Endpoint::State(s2)),
            target: Endpoint::Junction(j_term),
            label: "{y = 1} / {y = 99}".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });

        let mut sim = SimState::default();
        sim.init(&chart);
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&s2));
        assert_eq!(sim.vars.get("x"), Some(&Value::Int(12)));

        // Step from S2 into terminating junction j_term: cond_action runs (y = 1), trans_action skipped (y != 99)
        sim.step(&chart, None);
        assert!(sim.active_states.contains(&s2));
        assert_eq!(sim.vars.get("y"), Some(&Value::Int(1)));

        // M12: sanitize_loaded breaks parent cycles and fixes next_id
        let mut broken = Chart::blank();
        let a = 10;
        let b = 20;
        broken.states.push(StateNode {
            id: a,
            name: "A".to_string(),
            parent: Some(b),
            rect: Rect::new(0.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        broken.states.push(StateNode {
            id: b,
            name: "B".to_string(),
            parent: Some(a),
            rect: Rect::new(0.0, 0.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        broken.next_id = 1;
        broken.sanitize_loaded();
        assert!(broken.next_id > 20);
        assert!(!broken.is_ancestor(a, b) || !broken.is_ancestor(b, a));
    }

    #[test]
    fn inner_transitions_event_temporal_directed_send_and_step_back() {
        use crate::model::ChartEvent;
        use crate::sim::BreakpointHit;

        let mut chart = Chart::blank();
        chart.events.push(ChartEvent {
            name: "CLK".to_string(),
            description: String::new(),
        });
        chart.events.push(ChartEvent {
            name: "PING".to_string(),
            description: String::new(),
        });
        chart.symbols.push(Symbol {
            name: "ticks_sum".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });

        let sup = chart.alloc_id();
        let sub_a = chart.alloc_id();
        let sub_b = chart.alloc_id();
        chart.states.push(StateNode {
            id: sup,
            name: "Super".to_string(),
            parent: None,
            rect: Rect::new(20.0, 20.0, 300.0, 200.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "on every(2, tick): ticks_sum += 1;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: sub_a,
            name: "SubA".to_string(),
            parent: Some(sup),
            rect: Rect::new(40.0, 60.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: true,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: sub_b,
            name: "SubB".to_string(),
            parent: Some(sup),
            rect: Rect::new(180.0, 60.0, 100.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let td1 = chart.alloc_id();
        let td2 = chart.alloc_id();
        let t_inner = chart.alloc_id();
        chart.transitions.push(Transition {
            id: td1,
            source: None,
            target: Endpoint::State(sup),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: td2,
            source: None,
            target: Endpoint::State(sub_a),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t_inner,
            source: Some(Endpoint::State(sup)),
            target: Endpoint::State(sub_b),
            label: "[after(2, CLK)]".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: true,
            breakpoint: false,
        });

        let mut sim = SimState::default();
        sim.init(&chart);
        assert!(sim.active_states.contains(&sup));
        assert!(sim.active_states.contains(&sub_a));

        sim.step(&chart, Some("CLK"));
        assert!(sim.active_states.contains(&sub_a));
        // Second CLK triggers inner transition Super -> SubB without exiting Super, firing SubA exit_breakpoint
        sim.step(&chart, Some("CLK"));
        assert!(sim.active_states.contains(&sup));
        assert!(sim.active_states.contains(&sub_b));
        assert_eq!(sim.hit_breakpoint, Some(BreakpointHit::StateExit(sub_a)));
        // on every(2, tick) ran on tick 2
        assert_eq!(sim.vars.get("ticks_sum"), Some(&Value::Int(1)));

        // Step back restores tick 1 (SubA active)
        assert!(sim.can_step_back());
        assert!(sim.step_back());
        assert!(sim.active_states.contains(&sub_a));
        assert!(!sim.active_states.contains(&sub_b));

        // Coverage report
        let cov = sim.coverage_report(&chart);
        assert_eq!(cov.total_states, 3);
        assert!(cov.state_pct() > 0.0);
    }

    #[test]
    fn harness_presets_export_svg_mermaid_slx_and_clipboard() {
        use crate::export::{build_synthetic_slx_bytes, export_mermaid, export_svg, import_slx_bytes};
        use crate::harness::run_all_scenarios;
        use crate::model::AlignMode;
        use crate::settings::AppSettings;

        let settings = AppSettings::default();
        for preset in all_presets() {
            let reports = run_all_scenarios(&preset, &settings);
            assert!(!reports.is_empty(), "Preset '{}' should have scenarios", preset.name);
            for r in reports {
                assert!(r.passed, "Scenario '{}' in '{}' failed: {:?}", r.scenario_name, preset.name, r.assertions);
            }
        }

        let hvac = hvac_thermostat();
        let mut sim = SimState::default();
        sim.init(&hvac);
        let svg = export_svg(&hvac, &sim);
        assert!(svg.contains("<svg") && svg.contains("Standby") && svg.contains("Active"));
        let mmd = export_mermaid(&hvac);
        assert!(mmd.contains("stateDiagram-v2") && mmd.contains("Standby"));

        let xml = r#"<Stateflow><chart name="SlxDemo"><Children>
            <state SSID="1" name="Boot"><P Name="position">[40 40 160 90]</P></state>
            <state SSID="2" name="Run"><P Name="position">[280 40 160 90]</P></state>
            <transition SSID="3"><P Name="labelString">GO</P><src><P Name="SSID">1</P></src><dst><P Name="SSID">2</P></dst></transition>
            <data name="speed"><P Name="scope">INPUT_DATA</P><P Name="dataType">double</P></data>
            <event name="GO"/>
        </Children></chart></Stateflow>"#;
        let slx = build_synthetic_slx_bytes(xml);
        let imported = import_slx_bytes(&slx).expect("import synthetic slx");
        assert_eq!(imported.name, "SlxDemo");
        assert_eq!(imported.states.len(), 2);
        assert_eq!(imported.transitions.len(), 1);
        assert_eq!(imported.symbols.len(), 1);
        assert_eq!(imported.events.len(), 1);

        // Clipboard + Align
        let mut c = hvac_thermostat();
        let standby = c.state_by_name("Standby").unwrap().id;
        let fault = c.state_by_name("Fault").unwrap().id;
        let clip = c.clone_states_to_clipboard(&[standby]);
        let pasted = c.paste_clipboard(&clip, Vec2::new(40.0, 40.0));
        assert_eq!(pasted.len(), 1);
        c.align_states(&[standby, fault], AlignMode::Left);
        assert!((c.state(standby).unwrap().rect.x - c.state(fault).unwrap().rect.x).abs() < 0.01);
    }

    #[test]
    fn adversarial_audit_round2_fixes() {
        use crate::codegen::{generate_c, generate_rust};
        use crate::harness::run_scenario;
        use crate::model::{
            AlignMode, ChartEvent, DataType, Decomposition, Endpoint, JunctionKind, JunctionNode,
            Rect, StateNode, StimulusStep, Symbol, SymbolScope, TestAssertion, TestScenario,
            Transition, Value, Vec2,
        };
        use crate::settings::AppSettings;

        // 1. every(2, EV) and at(2, EV) fire ONLY on ticks where EV is active,
        //    not on subsequent None or unrelated-event ticks.
        let mut chart = Chart::blank();
        chart.events.push(ChartEvent {
            name: "EV".to_string(),
            description: String::new(),
        });
        chart.events.push(ChartEvent {
            name: "OTHER".to_string(),
            description: String::new(),
        });
        chart.symbols.push(Symbol {
            name: "ev_hits".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "at_hits".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        let s1 = chart.alloc_id();
        chart.states.push(StateNode {
            id: s1,
            name: "S1".to_string(),
            parent: None,
            rect: Rect::new(20.0, 20.0, 180.0, 100.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "on every(2, EV): ev_hits += 1;\non at(2, EV): at_hits += 1;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let td = chart.alloc_id();
        chart.transitions.push(Transition {
            id: td,
            source: None,
            target: Endpoint::State(s1),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });

        let mut sim = SimState::default();
        sim.init(&chart);
        sim.step(&chart, Some("EV")); // EV #1
        assert_eq!(sim.vars.get("ev_hits"), Some(&Value::Int(0)));
        assert_eq!(sim.vars.get("at_hits"), Some(&Value::Int(0)));

        sim.step(&chart, Some("EV")); // EV #2 -> fires once
        assert_eq!(sim.vars.get("ev_hits"), Some(&Value::Int(1)));
        assert_eq!(sim.vars.get("at_hits"), Some(&Value::Int(1)));

        // Subsequent None and OTHER ticks must NOT re-trigger every(2, EV) or at(2, EV)
        sim.step(&chart, None);
        sim.step(&chart, Some("OTHER"));
        assert_eq!(sim.vars.get("ev_hits"), Some(&Value::Int(1)));
        assert_eq!(sim.vars.get("at_hits"), Some(&Value::Int(1)));

        // 2. Chart::align_states with both parent and child selected does not double-move child
        let mut align_chart = Chart::blank();
        let p1 = align_chart.alloc_id();
        let c1 = align_chart.alloc_id();
        let p2 = align_chart.alloc_id();
        align_chart.states.push(StateNode {
            id: p1,
            name: "P1".to_string(),
            parent: None,
            rect: Rect::new(100.0, 40.0, 200.0, 140.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        align_chart.states.push(StateNode {
            id: c1,
            name: "C1".to_string(),
            parent: Some(p1),
            rect: Rect::new(125.0, 75.0, 80.0, 50.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        align_chart.states.push(StateNode {
            id: p2,
            name: "P2".to_string(),
            parent: None,
            rect: Rect::new(40.0, 220.0, 140.0, 90.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let orig_rel_x = align_chart.state(c1).unwrap().rect.x - align_chart.state(p1).unwrap().rect.x;
        align_chart.align_states(&[p1, c1, p2], AlignMode::Left);
        let new_p1_x = align_chart.state(p1).unwrap().rect.x;
        let new_c1_x = align_chart.state(c1).unwrap().rect.x;
        assert!((new_p1_x - 40.0).abs() < 0.01);
        assert!(((new_c1_x - new_p1_x) - orig_rel_x).abs() < 0.01);

        // 3. harness::run_scenario with two StimulusSteps sharing the same tick steps sim.tick once
        let scenario = TestScenario {
            id: 901,
            name: "SameTickMultiEvent".to_string(),
            duration_ticks: 1,
            steps: vec![
                StimulusStep {
                    tick: 0,
                    set_vars: Vec::new(),
                    fire_event: Some("EV".to_string()),
                },
                StimulusStep {
                    tick: 0,
                    set_vars: Vec::new(),
                    fire_event: Some("OTHER".to_string()),
                },
            ],
            assertions: vec![TestAssertion {
                tick: 0,
                description: "S1 active".to_string(),
                expression: "in(S1)".to_string(),
            }],
        };
        let report = run_scenario(&chart, &scenario, &AppSettings::default());
        assert!(report.passed);
        assert_eq!(report.total_ticks, 1);

        // 4. Terminating connective junction skips transition actions in both sim and codegen
        let mut term_chart = Chart::blank();
        term_chart.symbols.push(Symbol {
            name: "y".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        let ts1 = term_chart.alloc_id();
        let tj = term_chart.alloc_id();
        let ttd = term_chart.alloc_id();
        let ttr = term_chart.alloc_id();
        term_chart.states.push(StateNode {
            id: ts1,
            name: "A".to_string(),
            parent: None,
            rect: Rect::new(20.0, 20.0, 120.0, 80.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        term_chart.junctions.push(JunctionNode {
            id: tj,
            parent: None,
            pos: Vec2::new(200.0, 60.0),
            kind: JunctionKind::Connective,
        });
        term_chart.transitions.push(Transition {
            id: ttd,
            source: None,
            target: Endpoint::State(ts1),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        term_chart.transitions.push(Transition {
            id: ttr,
            source: Some(Endpoint::State(ts1)),
            target: Endpoint::Junction(tj),
            label: "{y = 1} / {y = 99}".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        let c_out = generate_c(&term_chart);
        let rs_out = generate_rust(&term_chart);
        assert!(!c_out.contains("y = 99"), "C codegen should skip transition action on terminating junction");
        assert!(!rs_out.contains("y = 99"), "Rust codegen should skip transition action on terminating junction");
    }

    #[test]
    fn advanced_functions_messages_types_autolayout_and_exports() {
        use crate::export::{export_scxml, export_slx_bytes, import_slx_bytes};
        use crate::model::{
            ChartFunction, ChartMessage, DataType, Decomposition, Endpoint, EnumDef, Rect,
            StateNode, StructDef, Symbol, SymbolScope, Transition, Value, Vec2,
        };
        use crate::settings::AppSettings;

        // 1. ChartFunction + ChartMessage + EnumDef + StructDef + Fixed-Size Arrays + step_back
        let mut chart = Chart::blank();
        chart.name = "AdvancedFeatures".to_string();
        chart.enums.push(EnumDef {
            name: "Mode".to_string(),
            variants: vec![("Off".to_string(), 0), ("High".to_string(), 2)],
        });
        chart.structs.push(StructDef {
            name: "Telemetry".to_string(),
            fields: vec![
                ("temp".to_string(), DataType::Float),
                ("count".to_string(), DataType::Int),
            ],
        });
        let fn_id = chart.alloc_id();
        chart.functions.push(ChartFunction {
            id: fn_id,
            name: "scale_val".to_string(),
            params: vec![
                ("x".to_string(), DataType::Int),
                ("k".to_string(), DataType::Int),
            ],
            return_type: DataType::Int,
            body: "return x * k + 1;".to_string(),
        });
        chart.messages.push(ChartMessage {
            name: "CMD".to_string(),
            data_type: DataType::Int,
            queue_capacity: 2,
        });
        chart.symbols.push(Symbol {
            name: "buf".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: Some(4),
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "tel".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Float,
            initial_value: Value::Float(0.0),
            min: None,
            max: None,
            array_len: None,
            struct_type: Some("Telemetry".to_string()),
        });
        chart.symbols.push(Symbol {
            name: "out_v".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "q_len".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });
        chart.symbols.push(Symbol {
            name: "rx_v".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        });

        let s1 = chart.alloc_id();
        let s2 = chart.alloc_id();
        chart.states.push(StateNode {
            id: s1,
            name: "Init".to_string(),
            parent: None,
            rect: Rect::new(40.0, 40.0, 180.0, 100.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: buf[1] = scale_val(Mode.High, 3); tel.count = 5; send_msg(CMD, 42); send_msg(CMD, 99); send_msg(CMD, 777);\nduring: q_len = length(CMD); out_v = buf[1] + tel.count;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        chart.states.push(StateNode {
            id: s2,
            name: "Done".to_string(),
            parent: None,
            rect: Rect::new(40.0, 40.0, 180.0, 100.0), // intentionally overlapping for auto_layout test
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: rx_v = receive(CMD); discard(CMD);".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        });
        let td = chart.alloc_id();
        let t12 = chart.alloc_id();
        chart.transitions.push(Transition {
            id: td,
            source: None,
            target: Endpoint::State(s1),
            label: String::new(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
        chart.transitions.push(Transition {
            id: t12,
            source: Some(Endpoint::State(s1)),
            target: Endpoint::State(s2),
            label: "[has_msg(CMD) && q_len == 2]".to_string(),
            priority: 1,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });

        let mut sim = SimState::default();
        sim.init(&chart);
        sim.step(&chart, None);
        // scale_val(2, 3) = 7, tel.count = 5 => out_v = 12; queue capacity 2 => q_len = 2 (777 dropped)
        assert_eq!(sim.vars.get("q_len"), Some(&Value::Int(2)));
        assert_eq!(sim.vars.get("out_v"), Some(&Value::Int(12)));

        sim.step(&chart, None);
        assert!(sim.active_states.contains(&s2));
        assert_eq!(sim.vars.get("rx_v"), Some(&Value::Int(99)));
        assert_eq!(sim.message_queues.get("CMD").map(|q| q.len()), Some(0));

        // step_back restores both arrays and message queues
        assert!(sim.step_back());
        assert!(sim.active_states.contains(&s1));
        assert_eq!(sim.message_queues.get("CMD").map(|q| q.len()), Some(2));

        // 2. Auto-layout separates overlapping sibling states
        chart.auto_layout();
        let r1 = chart.state(s1).unwrap().rect;
        let r2 = chart.state(s2).unwrap().rect;
        assert!(!r1.intersects(r2), "auto_layout should separate overlapping states");

        // 3. SLX export -> import round-trip & W3C SCXML export
        let hvac = hvac_thermostat();
        let slx_bytes = export_slx_bytes(&hvac);
        let imported = import_slx_bytes(&slx_bytes).expect("round-trip slx export");
        assert_eq!(imported.name, hvac.name);
        assert!(!imported.states.is_empty());

        let scxml = export_scxml(&hvac);
        assert!(scxml.contains("<scxml") && scxml.contains("Standby") && scxml.contains("<transition"));

        // 4. AppSettings show_minimap & recent_files
        let mut s = AppSettings::default();
        assert!(s.show_minimap);
        s.record_recent_file("/tmp/a.sf.json".to_string());
        s.record_recent_file("/tmp/b.sf.json".to_string());
        s.record_recent_file("/tmp/a.sf.json".to_string());
        assert_eq!(s.recent_files, vec!["/tmp/a.sf.json", "/tmp/b.sf.json"]);
    }
}
