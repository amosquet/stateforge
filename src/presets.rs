use crate::model::{
    Chart, ChartEvent, ChartFunction, DataType, Decomposition, Endpoint, JunctionKind,
    JunctionNode, NoteNode, Rect, StateNode, StimulusStep, Symbol, SymbolScope, TestAssertion,
    TestScenario, Transition, TruthTable, TtAction, TtCell, TtCondition, TtDecision, Value, Vec2,
};

pub fn all_presets() -> Vec<Chart> {
    vec![
        hvac_thermostat(),
        auto_transmission(),
        traffic_light(),
        bms_fault_manager(),
    ]
}

pub fn hvac_thermostat() -> Chart {
    let mut c = Chart {
        name: "HVAC_Thermostat".to_string(),
        description: "Hierarchical thermostat with History junction, temporal Fault recovery, and FanSpeedTable".to_string(),
        decomposition: Decomposition::Exclusive,
        next_id: 1,
        ..Default::default()
    };

    let standby = c.alloc_id();
    let active = c.alloc_id();
    let idle = c.alloc_id();
    let heating = c.alloc_id();
    let cooling = c.alloc_id();
    let fault = c.alloc_id();
    let hist = c.alloc_id();
    let tt_id = c.alloc_id();

    c.states = vec![
        StateNode {
            id: standby,
            name: "Standby".to_string(),
            parent: None,
            rect: Rect::new(60.0, 150.0, 170.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: heater = false;\ncooler = false;\nfan_speed = 0;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: active,
            name: "Active".to_string(),
            parent: None,
            rect: Rect::new(300.0, 70.0, 490.0, 350.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "during: FanSpeedTable();\nexit: heater = false;\ncooler = false;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: idle,
            name: "Idle".to_string(),
            parent: Some(active),
            rect: Rect::new(340.0, 145.0, 175.0, 115.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: heater = false;\ncooler = false;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: heating,
            name: "Heating".to_string(),
            parent: Some(active),
            rect: Rect::new(565.0, 125.0, 195.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: heater = true;\ncooler = false;\nduring: temp += 0.5;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: cooling,
            name: "Cooling".to_string(),
            parent: Some(active),
            rect: Rect::new(565.0, 275.0, 195.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: heater = false;\ncooler = true;\nduring: temp -= 0.5;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: fault,
            name: "Fault".to_string(),
            parent: None,
            rect: Rect::new(60.0, 325.0, 180.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: heater = false;\ncooler = false;\nfan_speed = 3;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
    ];

    c.junctions = vec![JunctionNode {
        id: hist,
        parent: Some(active),
        pos: Vec2::new(336.0, 385.0),
        kind: JunctionKind::History,
    }];

    let mut add_tr = |src: Option<Endpoint>, dst: Endpoint, label: &str, prio: u32, cx: f32, cy: f32| {
        let id = c.alloc_id();
        c.transitions.push(Transition {
            id,
            source: src,
            target: dst,
            label: label.to_string(),
            priority: prio,
            ctrl_offset: Vec2::new(cx, cy),
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
    };

    // Default transitions
    add_tr(None, Endpoint::State(standby), "", 1, 0.0, 0.0);
    add_tr(None, Endpoint::State(idle), "", 1, 0.0, 0.0);

    // Standby <-> Active
    add_tr(Some(Endpoint::State(standby)), Endpoint::State(active), "POWER", 1, 0.0, -28.0);
    add_tr(Some(Endpoint::State(active)), Endpoint::State(standby), "POWER", 2, 0.0, 28.0);

    // Active -> Fault, Fault -> Standby
    add_tr(
        Some(Endpoint::State(active)),
        Endpoint::State(fault),
        "[overheat_sensor]",
        1,
        24.0,
        24.0,
    );
    add_tr(
        Some(Endpoint::State(fault)),
        Endpoint::State(standby),
        "RESET [after(3, tick)]",
        1,
        -28.0,
        0.0,
    );

    // Idle <-> Heating / Cooling
    add_tr(
        Some(Endpoint::State(idle)),
        Endpoint::State(heating),
        "[temp < setpoint - 1.0]",
        1,
        0.0,
        -22.0,
    );
    add_tr(
        Some(Endpoint::State(heating)),
        Endpoint::State(idle),
        "[temp >= setpoint]",
        1,
        0.0,
        22.0,
    );
    add_tr(
        Some(Endpoint::State(idle)),
        Endpoint::State(cooling),
        "[temp > setpoint + 1.0]",
        2,
        -18.0,
        22.0,
    );
    add_tr(
        Some(Endpoint::State(cooling)),
        Endpoint::State(idle),
        "[temp <= setpoint]",
        1,
        18.0,
        -22.0,
    );

    c.symbols = vec![
        Symbol {
            name: "temp".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(21.5),
            min: Some(0.0),
            max: Some(45.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "setpoint".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(22.0),
            min: Some(10.0),
            max: Some(32.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "overheat_sensor".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "heater".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "cooler".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "fan_speed".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: Some(0.0),
            max: Some(3.0),
            array_len: None,
            struct_type: None,
        },
    ];

    c.events = vec![
        ChartEvent {
            name: "POWER".to_string(),
            description: "Toggle thermostat between Standby and Active".to_string(),
        },
        ChartEvent {
            name: "RESET".to_string(),
            description: "Clear Fault state after cooldown".to_string(),
        },
    ];

    c.functions = vec![ChartFunction {
        id: c.alloc_id(),
        name: "clamp_val".to_string(),
        params: vec![
            ("v".to_string(), DataType::Float),
            ("lo".to_string(), DataType::Float),
            ("hi".to_string(), DataType::Float),
        ],
        return_type: DataType::Float,
        body: "return clamp(v, lo, hi);".to_string(),
    }];

    c.truth_tables = vec![TruthTable {
        id: tt_id,
        name: "FanSpeedTable".to_string(),
        description: "Determines fan_speed (0..3) from thermal error and active mode".to_string(),
        conditions: vec![
            TtCondition {
                description: "HVAC heating or cooling active".to_string(),
                expression: "heater || cooler".to_string(),
            },
            TtCondition {
                description: "Large temperature error (>= 3.0)".to_string(),
                expression: "abs(temp - setpoint) >= 3.0".to_string(),
            },
            TtCondition {
                description: "Moderate temperature error (>= 1.5)".to_string(),
                expression: "abs(temp - setpoint) >= 1.5".to_string(),
            },
        ],
        decisions: vec![
            TtDecision {
                cells: vec![TtCell::False, TtCell::DontCare, TtCell::DontCare],
                action_index: 0,
            },
            TtDecision {
                cells: vec![TtCell::True, TtCell::True, TtCell::DontCare],
                action_index: 3,
            },
            TtDecision {
                cells: vec![TtCell::True, TtCell::False, TtCell::True],
                action_index: 2,
            },
            TtDecision {
                cells: vec![TtCell::True, TtCell::False, TtCell::False],
                action_index: 1,
            },
        ],
        actions: vec![
            TtAction {
                description: "Fan Off".to_string(),
                statements: "fan_speed = 0;".to_string(),
            },
            TtAction {
                description: "Fan Low".to_string(),
                statements: "fan_speed = 1;".to_string(),
            },
            TtAction {
                description: "Fan Medium".to_string(),
                statements: "fan_speed = 2;".to_string(),
            },
            TtAction {
                description: "Fan High".to_string(),
                statements: "fan_speed = 3;".to_string(),
            },
        ],
    }];

    let note_id = c.alloc_id();
    c.notes = vec![NoteNode {
        id: note_id,
        parent: Some(active),
        rect: Rect::new(340.0, 285.0, 200.0, 72.0),
        text: "History (H) remembers Idle/Heating/Cooling across POWER off/on.\nActive during: FanSpeedTable() sets fan_speed (0..3).".to_string(),
        color: 0x2a2518ff,
    }];

    let sc_id = c.alloc_id();
    c.scenarios = vec![TestScenario {
        id: sc_id,
        name: "PowerOn_Heating_FanHigh".to_string(),
        duration_ticks: 3,
        steps: vec![StimulusStep {
            tick: 1,
            set_vars: vec![("temp".to_string(), Value::Float(18.0))],
            fire_event: Some("POWER".to_string()),
        }],
        assertions: vec![
            TestAssertion {
                tick: 0,
                description: "Starts in Standby with heater off".to_string(),
                expression: "in(Standby) && !heater".to_string(),
            },
            TestAssertion {
                tick: 1,
                description: "POWER enters Active".to_string(),
                expression: "in(Active)".to_string(),
            },
            TestAssertion {
                tick: 3,
                description: "Low temp enters Heating with fan_speed == 3".to_string(),
                expression: "in(Heating) && heater && fan_speed == 3".to_string(),
            },
        ],
    }];

    c
}

pub fn auto_transmission() -> Chart {
    let mut c = Chart {
        name: "Automatic_Transmission".to_string(),
        description: "Parallel AND decomposition: GearSelection + ShiftLogic with send(UP/DOWN) broadcasts".to_string(),
        decomposition: Decomposition::Parallel,
        next_id: 1,
        ..Default::default()
    };

    let gear_sel = c.alloc_id();
    let first = c.alloc_id();
    let second = c.alloc_id();
    let third = c.alloc_id();
    let fourth = c.alloc_id();

    let shift_logic = c.alloc_id();
    let steady = c.alloc_id();
    let upshifting = c.alloc_id();
    let downshifting = c.alloc_id();

    c.states = vec![
        StateNode {
            id: gear_sel,
            name: "GearSelection".to_string(),
            parent: None,
            rect: Rect::new(40.0, 50.0, 740.0, 195.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: first,
            name: "First".to_string(),
            parent: Some(gear_sel),
            rect: Rect::new(70.0, 110.0, 130.0, 95.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: gear = 1;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: second,
            name: "Second".to_string(),
            parent: Some(gear_sel),
            rect: Rect::new(250.0, 110.0, 130.0, 95.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: gear = 2;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: third,
            name: "Third".to_string(),
            parent: Some(gear_sel),
            rect: Rect::new(430.0, 110.0, 130.0, 95.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: gear = 3;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: fourth,
            name: "Fourth".to_string(),
            parent: Some(gear_sel),
            rect: Rect::new(610.0, 110.0, 130.0, 95.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 4,
            actions_text: "entry: gear = 4;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: shift_logic,
            name: "ShiftLogic".to_string(),
            parent: None,
            rect: Rect::new(40.0, 275.0, 740.0, 230.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "during: up_thresh = gear * 20.0 + throttle * 0.25;\ndown_thresh = (gear - 1) * 18.0;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: steady,
            name: "Steady".to_string(),
            parent: Some(shift_logic),
            rect: Rect::new(80.0, 360.0, 180.0, 105.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: upshifting,
            name: "Upshifting".to_string(),
            parent: Some(shift_logic),
            rect: Rect::new(420.0, 330.0, 250.0, 75.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: downshifting,
            name: "Downshifting".to_string(),
            parent: Some(shift_logic),
            rect: Rect::new(420.0, 420.0, 250.0, 75.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
    ];

    let mut add_tr = |src: Option<Endpoint>, dst: Endpoint, label: &str, prio: u32, cx: f32, cy: f32| {
        let id = c.alloc_id();
        c.transitions.push(Transition {
            id,
            source: src,
            target: dst,
            label: label.to_string(),
            priority: prio,
            ctrl_offset: Vec2::new(cx, cy),
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
    };

    add_tr(None, Endpoint::State(first), "", 1, 0.0, 0.0);
    add_tr(None, Endpoint::State(steady), "", 1, 0.0, 0.0);

    add_tr(Some(Endpoint::State(first)), Endpoint::State(second), "UP", 1, 0.0, -20.0);
    add_tr(Some(Endpoint::State(second)), Endpoint::State(first), "DOWN", 2, 0.0, 20.0);
    add_tr(Some(Endpoint::State(second)), Endpoint::State(third), "UP", 1, 0.0, -20.0);
    add_tr(Some(Endpoint::State(third)), Endpoint::State(second), "DOWN", 2, 0.0, 20.0);
    add_tr(Some(Endpoint::State(third)), Endpoint::State(fourth), "UP", 1, 0.0, -20.0);
    add_tr(Some(Endpoint::State(fourth)), Endpoint::State(third), "DOWN", 1, 0.0, 20.0);

    add_tr(
        Some(Endpoint::State(steady)),
        Endpoint::State(upshifting),
        "[speed > up_thresh && gear < 4]",
        1,
        0.0,
        -24.0,
    );
    add_tr(
        Some(Endpoint::State(upshifting)),
        Endpoint::State(steady),
        "[speed <= up_thresh]",
        1,
        0.0,
        14.0,
    );
    add_tr(
        Some(Endpoint::State(upshifting)),
        Endpoint::State(steady),
        "[after(2, tick)] / send(UP)",
        2,
        0.0,
        42.0,
    );
    add_tr(
        Some(Endpoint::State(steady)),
        Endpoint::State(downshifting),
        "[speed < down_thresh && gear > 1]",
        2,
        0.0,
        18.0,
    );
    add_tr(
        Some(Endpoint::State(downshifting)),
        Endpoint::State(steady),
        "[speed >= down_thresh]",
        1,
        0.0,
        -14.0,
    );
    add_tr(
        Some(Endpoint::State(downshifting)),
        Endpoint::State(steady),
        "[after(2, tick)] / send(DOWN)",
        2,
        0.0,
        42.0,
    );

    c.symbols = vec![
        Symbol {
            name: "speed".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(15.0),
            min: Some(0.0),
            max: Some(140.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "throttle".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(30.0),
            min: Some(0.0),
            max: Some(100.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "gear".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(1),
            min: Some(1.0),
            max: Some(4.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "up_thresh".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Float,
            initial_value: Value::Float(27.5),
            min: Some(0.0),
            max: Some(140.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "down_thresh".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Float,
            initial_value: Value::Float(0.0),
            min: Some(0.0),
            max: Some(140.0),
            array_len: None,
            struct_type: None,
        },
    ];

    c.events = vec![
        ChartEvent {
            name: "UP".to_string(),
            description: "Shift up one gear".to_string(),
        },
        ChartEvent {
            name: "DOWN".to_string(),
            description: "Shift down one gear".to_string(),
        },
    ];

    let sc_id = c.alloc_id();
    c.scenarios = vec![TestScenario {
        id: sc_id,
        name: "Upshift_First_To_Second".to_string(),
        duration_ticks: 4,
        steps: vec![StimulusStep {
            tick: 1,
            set_vars: vec![("speed".to_string(), Value::Float(35.0))],
            fire_event: None,
        }],
        assertions: vec![
            TestAssertion {
                tick: 0,
                description: "Starts in First gear".to_string(),
                expression: "in(First) && gear == 1".to_string(),
            },
            TestAssertion {
                tick: 3,
                description: "Upshifts to Second gear after 2 ticks in Upshifting".to_string(),
                expression: "in(Second) && gear == 2".to_string(),
            },
        ],
    }];

    c
}

pub fn traffic_light() -> Chart {
    let mut c = Chart {
        name: "Traffic_Intersection".to_string(),
        description: "Timed intersection with Connective Junction branching for night_mode and pedestrian walk".to_string(),
        decomposition: Decomposition::Exclusive,
        next_id: 1,
        ..Default::default()
    };

    let green = c.alloc_id();
    let yellow = c.alloc_id();
    let red = c.alloc_id();
    let ped_walk = c.alloc_id();
    let flashing = c.alloc_id();
    let junc = c.alloc_id();

    c.states = vec![
        StateNode {
            id: green,
            name: "Green".to_string(),
            parent: None,
            rect: Rect::new(80.0, 90.0, 180.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: light_code = 2;\non PED_BTN: ped_pending = true;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: yellow,
            name: "Yellow".to_string(),
            parent: None,
            rect: Rect::new(370.0, 90.0, 180.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: light_code = 1;\non PED_BTN: ped_pending = true;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: red,
            name: "Red".to_string(),
            parent: None,
            rect: Rect::new(370.0, 290.0, 180.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: light_code = 0;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: ped_walk,
            name: "PedWalk".to_string(),
            parent: None,
            rect: Rect::new(80.0, 390.0, 180.0, 100.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 4,
            actions_text: "entry: light_code = 3;\nped_pending = false;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: flashing,
            name: "FlashingRed".to_string(),
            parent: None,
            rect: Rect::new(620.0, 290.0, 180.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 5,
            actions_text: "entry: light_code = 4;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
    ];

    c.junctions = vec![JunctionNode {
        id: junc,
        parent: None,
        pos: Vec2::new(280.0, 290.0),
        kind: JunctionKind::Connective,
    }];

    let mut add_tr = |src: Option<Endpoint>, dst: Endpoint, label: &str, prio: u32, cx: f32, cy: f32| {
        let id = c.alloc_id();
        c.transitions.push(Transition {
            id,
            source: src,
            target: dst,
            label: label.to_string(),
            priority: prio,
            ctrl_offset: Vec2::new(cx, cy),
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
    };

    add_tr(None, Endpoint::State(green), "", 1, 0.0, 0.0);
    add_tr(Some(Endpoint::State(green)), Endpoint::State(yellow), "[after(3, tick)]", 1, 0.0, -18.0);
    add_tr(Some(Endpoint::State(yellow)), Endpoint::State(red), "[after(1, tick)]", 1, 20.0, 0.0);
    add_tr(Some(Endpoint::State(red)), Endpoint::Junction(junc), "[after(3, tick)]", 1, 0.0, -16.0);

    add_tr(Some(Endpoint::Junction(junc)), Endpoint::State(flashing), "[night_mode]", 1, 140.0, -90.0);
    add_tr(Some(Endpoint::Junction(junc)), Endpoint::State(ped_walk), "[ped_pending]", 2, -20.0, 20.0);
    add_tr(Some(Endpoint::Junction(junc)), Endpoint::State(green), "", 3, -24.0, -14.0);

    add_tr(Some(Endpoint::State(ped_walk)), Endpoint::State(green), "[after(2, tick)]", 1, -24.0, 0.0);
    add_tr(Some(Endpoint::State(flashing)), Endpoint::State(green), "[!night_mode]", 1, 60.0, -90.0);

    c.symbols = vec![
        Symbol {
            name: "night_mode".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "light_code".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(2),
            min: Some(0.0),
            max: Some(4.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "ped_pending".to_string(),
            scope: SymbolScope::Local,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
    ];

    c.events = vec![ChartEvent {
        name: "PED_BTN".to_string(),
        description: "Pedestrian crosswalk request".to_string(),
    }];

    let sc_id = c.alloc_id();
    c.scenarios = vec![TestScenario {
        id: sc_id,
        name: "Full_Cycle_With_PedWalk".to_string(),
        duration_ticks: 8,
        steps: vec![StimulusStep {
            tick: 1,
            set_vars: vec![],
            fire_event: Some("PED_BTN".to_string()),
        }],
        assertions: vec![
            TestAssertion {
                tick: 0,
                description: "Starts in Green".to_string(),
                expression: "in(Green) && light_code == 2".to_string(),
            },
            TestAssertion {
                tick: 3,
                description: "Transitions to Yellow at tick 3".to_string(),
                expression: "in(Yellow) && light_code == 1".to_string(),
            },
            TestAssertion {
                tick: 4,
                description: "Transitions to Red at tick 4".to_string(),
                expression: "in(Red) && light_code == 0".to_string(),
            },
            TestAssertion {
                tick: 7,
                description: "Connective junction routes to PedWalk".to_string(),
                expression: "in(PedWalk) && light_code == 3".to_string(),
            },
        ],
    }];

    c
}

pub fn bms_fault_manager() -> Chart {
    let mut c = Chart {
        name: "EV_BMS_Supervisor".to_string(),
        description: "Parallel EV Battery Management System with thermal protection and contactor control".to_string(),
        decomposition: Decomposition::Parallel,
        next_id: 1,
        ..Default::default()
    };

    let pack_mode = c.alloc_id();
    let idle = c.alloc_id();
    let charging = c.alloc_id();
    let discharging = c.alloc_id();
    let shutdown = c.alloc_id();

    let thermal = c.alloc_id();
    let normal = c.alloc_id();
    let warning = c.alloc_id();
    let critical = c.alloc_id();

    c.states = vec![
        StateNode {
            id: pack_mode,
            name: "PackMode".to_string(),
            parent: None,
            rect: Rect::new(40.0, 50.0, 740.0, 220.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: idle,
            name: "Idle".to_string(),
            parent: Some(pack_mode),
            rect: Rect::new(70.0, 115.0, 145.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: contactor_closed = false;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: charging,
            name: "Charging".to_string(),
            parent: Some(pack_mode),
            rect: Rect::new(265.0, 100.0, 165.0, 95.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: contactor_closed = true;\nduring: soc += 1.5;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: discharging,
            name: "Discharging".to_string(),
            parent: Some(pack_mode),
            rect: Rect::new(265.0, 205.0, 165.0, 50.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: contactor_closed = true;\nduring: soc -= 1.0;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: shutdown,
            name: "SafeShutdown".to_string(),
            parent: Some(pack_mode),
            rect: Rect::new(540.0, 115.0, 205.0, 110.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 4,
            actions_text: "entry: contactor_closed = false;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: thermal,
            name: "ThermalWatch".to_string(),
            parent: None,
            rect: Rect::new(40.0, 300.0, 740.0, 175.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: String::new(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: normal,
            name: "Normal".to_string(),
            parent: Some(thermal),
            rect: Rect::new(80.0, 355.0, 170.0, 90.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 1,
            actions_text: "entry: fault_code = 0;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: warning,
            name: "Warning".to_string(),
            parent: Some(thermal),
            rect: Rect::new(320.0, 355.0, 170.0, 90.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 2,
            actions_text: "entry: fault_code = 1;".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
        StateNode {
            id: critical,
            name: "Critical".to_string(),
            parent: Some(thermal),
            rect: Rect::new(560.0, 355.0, 180.0, 90.0),
            decomposition: Decomposition::Exclusive,
            execution_order: 3,
            actions_text: "entry: fault_code = 2;\nsend(FAULT_TRIP);".to_string(),
            breakpoint: false,
            exit_breakpoint: false,
            is_subchart: false,
        },
    ];

    let mut add_tr = |src: Option<Endpoint>, dst: Endpoint, label: &str, prio: u32, cx: f32, cy: f32| {
        let id = c.alloc_id();
        c.transitions.push(Transition {
            id,
            source: src,
            target: dst,
            label: label.to_string(),
            priority: prio,
            ctrl_offset: Vec2::new(cx, cy),
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
    };

    add_tr(None, Endpoint::State(idle), "", 1, 0.0, 0.0);
    add_tr(None, Endpoint::State(normal), "", 1, 0.0, 0.0);

    add_tr(Some(Endpoint::State(idle)), Endpoint::State(charging), "[charge_cmd && soc < 95 && fault_code < 2]", 1, 0.0, -24.0);
    add_tr(Some(Endpoint::State(charging)), Endpoint::State(idle), "[!charge_cmd || soc >= 95]", 2, 0.0, 20.0);
    add_tr(Some(Endpoint::State(charging)), Endpoint::State(shutdown), "FAULT_TRIP", 1, 0.0, -18.0);
    add_tr(Some(Endpoint::State(discharging)), Endpoint::State(shutdown), "FAULT_TRIP", 1, 20.0, 18.0);
    add_tr(Some(Endpoint::State(shutdown)), Endpoint::State(idle), "RESET [fault_code < 2]", 1, 0.0, 60.0);

    add_tr(Some(Endpoint::State(normal)), Endpoint::State(warning), "[cell_temp >= 45.0]", 1, 0.0, -18.0);
    add_tr(Some(Endpoint::State(warning)), Endpoint::State(normal), "[cell_temp < 40.0]", 2, 0.0, 18.0);
    add_tr(Some(Endpoint::State(warning)), Endpoint::State(critical), "[cell_temp >= 60.0]", 1, 0.0, -18.0);
    add_tr(Some(Endpoint::State(critical)), Endpoint::State(warning), "[cell_temp < 50.0]", 1, 0.0, 18.0);

    c.symbols = vec![
        Symbol {
            name: "cell_temp".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(28.0),
            min: Some(0.0),
            max: Some(80.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "soc".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Float,
            initial_value: Value::Float(55.0),
            min: Some(0.0),
            max: Some(100.0),
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "charge_cmd".to_string(),
            scope: SymbolScope::Input,
            data_type: DataType::Bool,
            initial_value: Value::Bool(true),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "contactor_closed".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Bool,
            initial_value: Value::Bool(false),
            min: None,
            max: None,
            array_len: None,
            struct_type: None,
        },
        Symbol {
            name: "fault_code".to_string(),
            scope: SymbolScope::Output,
            data_type: DataType::Int,
            initial_value: Value::Int(0),
            min: Some(0.0),
            max: Some(2.0),
            array_len: None,
            struct_type: None,
        },
    ];

    c.events = vec![
        ChartEvent {
            name: "FAULT_TRIP".to_string(),
            description: "Trip contactor to SafeShutdown".to_string(),
        },
        ChartEvent {
            name: "RESET".to_string(),
            description: "Reset SafeShutdown once fault clears".to_string(),
        },
    ];

    let sc_id = c.alloc_id();
    c.scenarios = vec![TestScenario {
        id: sc_id,
        name: "Thermal_Critical_Trips_Contactor".to_string(),
        duration_ticks: 4,
        steps: vec![StimulusStep {
            tick: 2,
            set_vars: vec![("cell_temp".to_string(), Value::Float(65.0))],
            fire_event: None,
        }],
        assertions: vec![
            TestAssertion {
                tick: 0,
                description: "Starts in Idle and Normal".to_string(),
                expression: "in(Idle) && in(Normal) && !contactor_closed".to_string(),
            },
            TestAssertion {
                tick: 1,
                description: "Enters Charging with contactor closed".to_string(),
                expression: "in(Charging) && contactor_closed".to_string(),
            },
            TestAssertion {
                tick: 3,
                description: "Overtemp reaches Critical and trips SafeShutdown".to_string(),
                expression: "in(Critical) && in(SafeShutdown) && !contactor_closed && fault_code == 2".to_string(),
            },
        ],
    }];

    c
}
