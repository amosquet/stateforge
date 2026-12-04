use crate::model::{Chart, TestScenario};
use crate::settings::AppSettings;
use crate::sim::{CoverageReport, QueuedEvent, SimState};

#[derive(Debug, Clone)]
pub struct AssertionResult {
    pub tick: u64,
    pub description: String,
    pub expression: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct ScenarioReport {
    pub scenario_id: u64,
    pub scenario_name: String,
    pub total_ticks: u64,
    pub passed: bool,
    pub assertions: Vec<AssertionResult>,
    pub coverage: CoverageReport,
}

fn eval_assertions_at_tick(
    chart: &Chart,
    sim: &SimState,
    scenario: &TestScenario,
    tick: u64,
    out: &mut Vec<AssertionResult>,
) {
    for a in scenario.assertions.iter().filter(|a| a.tick == tick) {
        let (passed, detail) = match sim.eval_condition_preview(chart, &a.expression) {
            Ok(true) => (true, "OK".to_string()),
            Ok(false) => (false, format!("Evaluated to false at tick {}", tick)),
            Err(err) => (false, format!("Eval error: {}", err)),
        };
        out.push(AssertionResult {
            tick,
            description: a.description.clone(),
            expression: a.expression.clone(),
            passed,
            detail,
        });
    }
}

pub fn run_scenario(
    chart: &Chart,
    scenario: &TestScenario,
    settings: &AppSettings,
) -> ScenarioReport {
    let mut sim = SimState::default();
    sim.apply_settings(settings);
    sim.init(chart);

    let mut assertions = Vec::new();
    eval_assertions_at_tick(chart, &sim, scenario, 0, &mut assertions);

    for tick in 1..=scenario.duration_ticks {
        let mut events_for_tick: Vec<String> = Vec::new();
        for step in scenario.steps.iter().filter(|s| s.tick == tick) {
            for (name, val) in &step.set_vars {
                let coerced = if let Some(sym) = chart.symbols.iter().find(|sym| sym.name == *name) {
                    val.coerce_to(sym.data_type)
                } else {
                    *val
                };
                sim.vars.insert(name.clone(), coerced);
            }
            if let Some(ev) = &step.fire_event {
                if !ev.trim().is_empty() {
                    events_for_tick.push(ev.clone());
                }
            }
        }

        if events_for_tick.is_empty() {
            sim.step(chart, None);
        } else {
            for ev in events_for_tick.iter().skip(1) {
                sim.event_queue.push_back(QueuedEvent {
                    name: ev.clone(),
                    target: None,
                });
            }
            sim.step(chart, Some(events_for_tick[0].as_str()));
        }

        eval_assertions_at_tick(chart, &sim, scenario, tick, &mut assertions);
    }

    let coverage = sim.coverage_report(chart);
    let passed = assertions.iter().all(|a| a.passed);

    ScenarioReport {
        scenario_id: scenario.id,
        scenario_name: scenario.name.clone(),
        total_ticks: scenario.duration_ticks,
        passed,
        assertions,
        coverage,
    }
}

pub fn run_all_scenarios(chart: &Chart, settings: &AppSettings) -> Vec<ScenarioReport> {
    chart
        .scenarios
        .iter()
        .map(|s| run_scenario(chart, s, settings))
        .collect()
}
