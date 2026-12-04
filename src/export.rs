use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;

use flate2::read::DeflateDecoder;

use crate::model::{
    Chart, ChartEvent, DataType, Decomposition, Endpoint, JunctionKind, JunctionNode, NoteNode,
    StateId, StateNode, Symbol, SymbolScope, Transition, Value, Vec2,
};
use crate::sim::SimState;

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn chart_bounds(chart: &Chart) -> (f32, f32, f32, f32) {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for s in &chart.states {
        min_x = min_x.min(s.rect.x);
        min_y = min_y.min(s.rect.y);
        max_x = max_x.max(s.rect.right());
        max_y = max_y.max(s.rect.bottom());
    }
    for j in &chart.junctions {
        min_x = min_x.min(j.pos.x - 14.0);
        min_y = min_y.min(j.pos.y - 14.0);
        max_x = max_x.max(j.pos.x + 14.0);
        max_y = max_y.max(j.pos.y + 14.0);
    }
    for n in &chart.notes {
        min_x = min_x.min(n.rect.x);
        min_y = min_y.min(n.rect.y);
        max_x = max_x.max(n.rect.right());
        max_y = max_y.max(n.rect.bottom());
    }

    if !min_x.is_finite() {
        return (0.0, 0.0, 400.0, 300.0);
    }

    let pad = 50.0;
    let x = min_x - pad;
    let y = min_y - pad;
    let w = (max_x - min_x + pad * 2.0).max(100.0);
    let h = (max_y - min_y + pad * 2.0).max(100.0);
    (x, y, w, h)
}

fn endpoint_border_point(chart: &Chart, ep: Endpoint, toward: Vec2) -> Vec2 {
    match ep {
        Endpoint::State(id) => chart
            .state(id)
            .map(|s| s.rect.clamp_to_border(toward))
            .unwrap_or(toward),
        Endpoint::Junction(id) => chart.junction(id).map(|j| j.pos).unwrap_or(toward),
    }
}

pub fn export_svg(chart: &Chart, sim: &SimState) -> String {
    let (vx, vy, vw, vh) = chart_bounds(chart);
    let mut svg = String::with_capacity(4096);

    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{:.1} {:.1} {:.1} {:.1}\" width=\"{:.0}\" height=\"{:.0}\" style=\"background:#13161d;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif\">",
        vx, vy, vw, vh, vw, vh
    );

    let _ = writeln!(
        svg,
        "  <defs>\n    <marker id=\"arrow\" markerWidth=\"10\" markerHeight=\"8\" refX=\"9\" refY=\"4\" orient=\"auto\">\n      <path d=\"M0,0 L10,4 L0,8 Z\" fill=\"#94a3b8\" />\n    </marker>\n    <marker id=\"arrow-active\" markerWidth=\"10\" markerHeight=\"8\" refX=\"9\" refY=\"4\" orient=\"auto\">\n      <path d=\"M0,0 L10,4 L0,8 Z\" fill=\"#38bdf8\" />\n    </marker>\n  </defs>"
    );

    let _ = writeln!(
        svg,
        "  <rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"#13161d\" />",
        vx, vy, vw, vh
    );

    // States sorted by depth (parents before children)
    for st in chart.states_sorted_by_depth() {
        let is_active = sim.active_states.contains(&st.id);
        let stroke = if is_active { "#38bdf8" } else { "#475569" };
        let stroke_w = if is_active { "2.5" } else { "1.5" };
        let fill = if is_active { "#172536" } else { "#1e2430" };
        let (rx, dash) = match st.decomposition {
            Decomposition::Exclusive => ("8", ""),
            Decomposition::Parallel => ("2", " stroke-dasharray=\"6,4\""),
        };

        let _ = writeln!(
            svg,
            "  <rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\"{} />",
            st.rect.x, st.rect.y, st.rect.w, st.rect.h, rx, rx, fill, stroke, stroke_w, dash
        );

        let header_y = st.rect.y + 26.0;
        if st.rect.h > 28.0 {
            let _ = writeln!(
                svg,
                "  <line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{}\" stroke-width=\"1\" stroke-opacity=\"0.6\" />",
                st.rect.x,
                header_y,
                st.rect.right(),
                header_y,
                stroke
            );
        }

        let title_fill = if is_active { "#7dd3fc" } else { "#e2e8f0" };
        let _ = writeln!(
            svg,
            "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"{}\" font-size=\"13\" font-weight=\"600\">{}</text>",
            st.rect.x + 10.0,
            st.rect.y + 18.0,
            title_fill,
            xml_escape(&st.name)
        );

        if !st.actions_text.trim().is_empty() {
            let mut line_y = header_y + 16.0;
            for line in st.actions_text.lines() {
                if line_y > st.rect.bottom() - 6.0 {
                    break;
                }
                let _ = writeln!(
                    svg,
                    "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#94a3b8\" font-size=\"11\" font-family=\"ui-monospace,SFMono-Regular,Menlo,monospace\">{}</text>",
                    st.rect.x + 10.0,
                    line_y,
                    xml_escape(line)
                );
                line_y += 14.0;
            }
        }
    }

    // Notes
    for n in &chart.notes {
        let _ = writeln!(
            svg,
            "  <rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"4\" ry=\"4\" fill=\"#2a2518\" stroke=\"#eab308\" stroke-width=\"1\" stroke-dasharray=\"4,3\" />",
            n.rect.x, n.rect.y, n.rect.w, n.rect.h
        );
        let mut line_y = n.rect.y + 18.0;
        for line in n.text.lines() {
            if line_y > n.rect.bottom() - 6.0 {
                break;
            }
            let _ = writeln!(
                svg,
                "  <text x=\"{:.1}\" y=\"{:.1}\" fill=\"#fde047\" font-size=\"11\">{}</text>",
                n.rect.x + 8.0,
                line_y,
                xml_escape(line)
            );
            line_y += 14.0;
        }
    }

    // Transitions
    for t in &chart.transitions {
        let Some(dst_center) = chart.endpoint_pos(t.target) else {
            continue;
        };

        let (src_pt, dst_pt, is_default) = match t.source {
            Some(src_ep) => {
                let Some(src_center) = chart.endpoint_pos(src_ep) else {
                    continue;
                };
                let sp = endpoint_border_point(chart, src_ep, dst_center);
                let dp = endpoint_border_point(chart, t.target, sp);
                let _ = src_center;
                (sp, dp, false)
            }
            None => {
                let dp = match t.target {
                    Endpoint::State(sid) => chart
                        .state(sid)
                        .map(|s| Vec2::new(s.rect.x + 22.0, s.rect.y))
                        .unwrap_or(dst_center),
                    Endpoint::Junction(_) => dst_center,
                };
                let sp = Vec2::new(dp.x - 22.0, dp.y - 22.0);
                (sp, dp, true)
            }
        };

        let fired = sim.last_fired_transitions.contains(&t.id);
        let stroke = if fired { "#38bdf8" } else { "#94a3b8" };
        let marker = if fired {
            "url(#arrow-active)"
        } else {
            "url(#arrow)"
        };

        if is_default {
            let _ = writeln!(
                svg,
                "  <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"4\" fill=\"{}\" />",
                src_pt.x, src_pt.y, stroke
            );
        }

        let ctrl = Vec2::new(
            (src_pt.x + dst_pt.x) * 0.5 + t.ctrl_offset.x,
            (src_pt.y + dst_pt.y) * 0.5 + t.ctrl_offset.y,
        );

        let _ = writeln!(
            svg,
            "  <path d=\"M {:.1},{:.1} Q {:.1},{:.1} {:.1},{:.1}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.6\" marker-end=\"{}\" />",
            src_pt.x, src_pt.y, ctrl.x, ctrl.y, dst_pt.x, dst_pt.y, stroke, marker
        );

        if !t.label.trim().is_empty() {
            let lx = 0.25 * src_pt.x + 0.5 * ctrl.x + 0.25 * dst_pt.x + t.label_offset.x;
            let ly = 0.25 * src_pt.y + 0.5 * ctrl.y + 0.25 * dst_pt.y + t.label_offset.y;
            let pill_w = (t.label.len() as f32 * 6.5 + 12.0).max(28.0);
            let pill_h = 18.0;
            let _ = writeln!(
                svg,
                "  <rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" rx=\"4\" ry=\"4\" fill=\"#0f172a\" fill-opacity=\"0.9\" stroke=\"{}\" stroke-width=\"0.8\" />",
                lx - pill_w * 0.5,
                ly - pill_h * 0.5,
                pill_w,
                pill_h,
                stroke
            );
            let _ = writeln!(
                svg,
                "  <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#e2e8f0\" font-size=\"10.5\" font-family=\"ui-monospace,SFMono-Regular,Menlo,monospace\">{}</text>",
                lx,
                ly + 3.5,
                xml_escape(&t.label)
            );
        }
    }

    // Junctions
    for j in &chart.junctions {
        match j.kind {
            JunctionKind::Connective => {
                let _ = writeln!(
                    svg,
                    "  <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"6\" fill=\"#cbd5e1\" stroke=\"#0f172a\" stroke-width=\"1.5\" />",
                    j.pos.x, j.pos.y
                );
            }
            JunctionKind::History | JunctionKind::DeepHistory => {
                let label = if j.kind == JunctionKind::DeepHistory {
                    "H*"
                } else {
                    "H"
                };
                let _ = writeln!(
                    svg,
                    "  <circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"11\" fill=\"#1e293b\" stroke=\"#f59e0b\" stroke-width=\"1.8\" />",
                    j.pos.x, j.pos.y
                );
                let _ = writeln!(
                    svg,
                    "  <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#fbbf24\" font-size=\"11\" font-weight=\"700\">{}</text>",
                    j.pos.x,
                    j.pos.y + 4.0,
                    label
                );
            }
        }
    }

    let _ = writeln!(svg, "</svg>");
    svg
}

fn mermaid_id(name: &str, id: u64) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if clean.is_empty() || clean.starts_with(|c: char| c.is_ascii_digit()) {
        format!("S_{}_{}", id, clean)
    } else {
        clean
    }
}

fn mermaid_endpoint_id(chart: &Chart, ep: Endpoint) -> String {
    match ep {
        Endpoint::State(id) => chart
            .state(id)
            .map(|s| mermaid_id(&s.name, s.id))
            .unwrap_or_else(|| format!("State_{}", id)),
        Endpoint::Junction(id) => format!("J_{}", id),
    }
}

fn emit_mermaid_container(
    chart: &Chart,
    parent: Option<StateId>,
    indent: usize,
    emitted_transitions: &mut HashSet<u64>,
    out: &mut String,
) {
    let pad = "    ".repeat(indent);

    for t in chart.default_transitions_for(parent) {
        emitted_transitions.insert(t.id);
        let dst = mermaid_endpoint_id(chart, t.target);
        if t.label.trim().is_empty() {
            let _ = writeln!(out, "{}[*] --> {}", pad, dst);
        } else {
            let _ = writeln!(out, "{}[*] --> {} : {}", pad, dst, t.label.trim());
        }
    }

    let is_parallel = match parent {
        None => chart.decomposition == Decomposition::Parallel,
        Some(pid) => chart
            .state(pid)
            .is_some_and(|s| s.decomposition == Decomposition::Parallel),
    };

    let children = chart.children_of(parent);
    for (idx, &cid) in children.iter().enumerate() {
        if is_parallel && idx > 0 {
            let _ = writeln!(out, "{}--", pad);
        }
        let Some(st) = chart.state(cid) else {
            continue;
        };
        let sid = mermaid_id(&st.name, st.id);
        let grand_children = chart.children_of(Some(st.id));
        if !grand_children.is_empty() {
            let _ = writeln!(out, "{}state \"{}\" as {} {{", pad, st.name, sid);
            emit_mermaid_container(chart, Some(st.id), indent + 1, emitted_transitions, out);
            let _ = writeln!(out, "{}}}", pad);
        } else {
            let _ = writeln!(out, "{}state \"{}\" as {}", pad, st.name, sid);
            for line in st.actions_text.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    let _ = writeln!(out, "{}{} : {}", pad, sid, trimmed);
                }
            }
        }
    }

    for j in &chart.junctions {
        if j.parent == parent && j.kind == JunctionKind::Connective {
            let _ = writeln!(out, "{}state J_{} <<choice>>", pad, j.id);
        }
    }

    for t in &chart.transitions {
        if emitted_transitions.contains(&t.id) {
            continue;
        }
        let Some(src) = t.source else {
            continue;
        };
        if chart.endpoint_parent(src) == parent && chart.endpoint_parent(t.target) == parent {
            emitted_transitions.insert(t.id);
            let src_id = mermaid_endpoint_id(chart, src);
            let dst_id = mermaid_endpoint_id(chart, t.target);
            if t.label.trim().is_empty() {
                let _ = writeln!(out, "{}{} --> {}", pad, src_id, dst_id);
            } else {
                let _ = writeln!(out, "{}{} --> {} : {}", pad, src_id, dst_id, t.label.trim());
            }
        }
    }
}

pub fn export_mermaid(chart: &Chart) -> String {
    let mut out = String::with_capacity(1024);
    let _ = writeln!(out, "stateDiagram-v2");
    let _ = writeln!(out, "    %% {}", chart.name);
    if !chart.description.trim().is_empty() {
        let _ = writeln!(out, "    %% {}", chart.description.trim());
    }

    let mut emitted_transitions = HashSet::new();
    emit_mermaid_container(chart, None, 1, &mut emitted_transitions, &mut out);

    // Emit any remaining cross-hierarchy transitions at top level
    for t in &chart.transitions {
        if emitted_transitions.contains(&t.id) {
            continue;
        }
        let src_id = match t.source {
            Some(src) => mermaid_endpoint_id(chart, src),
            None => "[*]".to_string(),
        };
        let dst_id = mermaid_endpoint_id(chart, t.target);
        if t.label.trim().is_empty() {
            let _ = writeln!(out, "    {} --> {}", src_id, dst_id);
        } else {
            let _ = writeln!(out, "    {} --> {} : {}", src_id, dst_id, t.label.trim());
        }
    }

    // Notes
    for n in &chart.notes {
        let anchor = n
            .parent
            .and_then(|pid| chart.state(pid))
            .map(|s| mermaid_id(&s.name, s.id))
            .or_else(|| {
                chart
                    .states
                    .first()
                    .map(|s| mermaid_id(&s.name, s.id))
            });
        let text = n.text.replace('\n', " ");
        if let Some(target_id) = anchor {
            let _ = writeln!(out, "    note right of {}: {}", target_id, text);
        } else {
            let _ = writeln!(out, "    %% Note: {}", text);
        }
    }

    out
}

// ============================================================================
// Pure-Rust ZIP + Simulink .slx Stateflow XML Importer
// ============================================================================

fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let b = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let b = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn decompress_zip_entry(
    bytes: &[u8],
    method: u16,
    comp_size: usize,
    local_offset: usize,
) -> Result<String, String> {
    if bytes.get(local_offset..local_offset + 4) != Some(b"PK\x03\x04") {
        return Err("Invalid ZIP local file header".to_string());
    }
    let local_name_len =
        read_u16_le(bytes, local_offset + 26).ok_or("Truncated local header")? as usize;
    let local_extra_len =
        read_u16_le(bytes, local_offset + 28).ok_or("Truncated local header")? as usize;
    let data_start = local_offset + 30 + local_name_len + local_extra_len;
    let data_slice = bytes
        .get(data_start..data_start + comp_size)
        .ok_or("Truncated ZIP file payload")?;

    const MAX_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
    let raw_bytes = match method {
        0 => {
            if data_slice.len() > MAX_UNCOMPRESSED_BYTES {
                return Err(format!(
                    "stateflow.xml exceeds maximum allowed size ({} bytes)",
                    MAX_UNCOMPRESSED_BYTES
                ));
            }
            data_slice.to_vec()
        }
        8 => {
            let decoder = DeflateDecoder::new(data_slice);
            let mut limited = decoder.take((MAX_UNCOMPRESSED_BYTES + 1) as u64);
            let mut out = Vec::new();
            limited
                .read_to_end(&mut out)
                .map_err(|e| format!("Deflate decompression failed: {}", e))?;
            if out.len() > MAX_UNCOMPRESSED_BYTES {
                return Err(format!(
                    "Decompressed stateflow.xml exceeds maximum allowed size ({} bytes)",
                    MAX_UNCOMPRESSED_BYTES
                ));
            }
            out
        }
        other => return Err(format!("Unsupported ZIP compression method: {}", other)),
    };

    String::from_utf8(raw_bytes).map_err(|e| format!("Invalid UTF-8 in stateflow.xml: {}", e))
}

fn extract_stateflow_xmls_from_zip(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.len() < 22 {
        return Err("ZIP archive too small".to_string());
    }

    // Locate End of Central Directory (PK\x05\x06)
    let search_start = bytes.len().saturating_sub(65557);
    let mut eocd_pos = None;
    for i in (search_start..=bytes.len() - 22).rev() {
        if &bytes[i..i + 4] == b"PK\x05\x06" {
            eocd_pos = Some(i);
            break;
        }
    }
    let eocd = eocd_pos.ok_or_else(|| "ZIP End of Central Directory not found".to_string())?;
    let cd_entries = read_u16_le(bytes, eocd + 10).ok_or("Invalid EOCD")? as usize;
    let cd_offset = read_u32_le(bytes, eocd + 16).ok_or("Invalid EOCD")? as usize;

    let mut cursor = cd_offset;
    let mut exact_entries: Vec<(String, u16, usize, usize)> = Vec::new();
    let mut split_chart_entries: Vec<(String, u16, usize, usize)> = Vec::new();
    let mut fallback_entries: Vec<(String, u16, usize, usize)> = Vec::new();

    for _ in 0..cd_entries {
        if bytes.get(cursor..cursor + 4) != Some(b"PK\x01\x02") {
            return Err("Invalid ZIP central directory header".to_string());
        }
        let method = read_u16_le(bytes, cursor + 10).ok_or("Truncated CD entry")?;
        let comp_size = read_u32_le(bytes, cursor + 20).ok_or("Truncated CD entry")? as usize;
        let name_len = read_u16_le(bytes, cursor + 28).ok_or("Truncated CD entry")? as usize;
        let extra_len = read_u16_le(bytes, cursor + 30).ok_or("Truncated CD entry")? as usize;
        let comment_len = read_u16_le(bytes, cursor + 32).ok_or("Truncated CD entry")? as usize;
        let local_offset = read_u32_le(bytes, cursor + 42).ok_or("Truncated CD entry")? as usize;

        let name_bytes = bytes
            .get(cursor + 46..cursor + 46 + name_len)
            .ok_or("Truncated CD filename")?;
        let name = std::str::from_utf8(name_bytes).unwrap_or("");

        if name == "simulink/stateflow.xml" {
            exact_entries.push((name.to_string(), method, comp_size, local_offset));
        } else if name.starts_with("simulink/stateflow/chart_") && name.ends_with(".xml") {
            split_chart_entries.push((name.to_string(), method, comp_size, local_offset));
        } else if name.ends_with("stateflow.xml") {
            fallback_entries.push((name.to_string(), method, comp_size, local_offset));
        }

        cursor += 46 + name_len + extra_len + comment_len;
    }

    let mut chosen = if !exact_entries.is_empty() {
        exact_entries
    } else if !split_chart_entries.is_empty() {
        split_chart_entries
    } else {
        fallback_entries
    };

    if chosen.is_empty() {
        return Err(
            "This .slx file is a Simulink model with no Stateflow charts inside".to_string(),
        );
    }

    chosen.sort_by(|a, b| a.0.cmp(&b.0));
    let mut xmls = Vec::with_capacity(chosen.len());
    for (_, method, comp_size, local_offset) in chosen {
        xmls.push(decompress_zip_entry(bytes, method, comp_size, local_offset)?);
    }
    Ok(xmls)
}

fn xml_prop<'a>(node: roxmltree::Node<'a, 'a>, key: &str) -> Option<&'a str> {
    if let Some(attr) = node.attribute(key) {
        return Some(attr);
    }
    for child in node.children().filter(|c| c.is_element()) {
        if child.tag_name().name() == "P" && child.attribute("Name") == Some(key) {
            if let Some(t) = child.text() {
                return Some(t);
            }
        }
    }
    None
}

fn parse_rect_str(s: &str) -> (f32, f32, f32, f32) {
    let nums: Vec<f32> = s
        .trim_matches(|c| c == '[' || c == ']' || c == ' ')
        .split(|c: char| c == ' ' || c == ',' || c == ';')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f32>().ok())
        .collect();
    if nums.len() >= 4 {
        (nums[0], nums[1], nums[2].max(60.0), nums[3].max(40.0))
    } else if nums.len() >= 2 {
        (nums[0], nums[1], 140.0, 80.0)
    } else {
        (60.0, 60.0, 140.0, 80.0)
    }
}

fn parse_pos_str(s: &str) -> Vec2 {
    let nums: Vec<f32> = s
        .trim_matches(|c| c == '[' || c == ']' || c == ' ')
        .split(|c: char| c == ' ' || c == ',' || c == ';')
        .filter(|p| !p.is_empty())
        .filter_map(|p| p.parse::<f32>().ok())
        .collect();
    if nums.len() >= 2 {
        Vec2::new(nums[0], nums[1])
    } else {
        Vec2::new(100.0, 100.0)
    }
}

fn parse_slx_decomposition(s: Option<&str>) -> Decomposition {
    match s.unwrap_or("") {
        "PARALLEL_AND" | "Parallel" | "AND" | "AND_STATE" => Decomposition::Parallel,
        _ => Decomposition::Exclusive,
    }
}

fn collect_slx_elements(
    node: roxmltree::Node<'_, '_>,
    parent_state: Option<StateId>,
    chart: &mut Chart,
    ssid_map: &mut HashMap<String, Endpoint>,
    raw_transitions: &mut Vec<(Option<String>, String, String, u32)>,
) {
    for child in node.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "state" => {
                let slx_state_type = xml_prop(child, "type").unwrap_or("");
                if slx_state_type == "FUNC_STATE" {
                    continue;
                }
                if slx_state_type == "GROUP_STATE" {
                    let nid = chart.alloc_id();
                    let text = xml_prop(child, "labelString")
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let (x, y, w, h) = xml_prop(child, "position")
                        .map(parse_rect_str)
                        .unwrap_or((60.0, 60.0, 180.0, 60.0));
                    if !text.is_empty() {
                        chart.notes.push(NoteNode {
                            id: nid,
                            parent: parent_state,
                            rect: crate::model::Rect::new(x, y, w, h),
                            text,
                            color: 0x2a2518ff,
                        });
                    }
                    continue;
                }
                let sid = chart.alloc_id();
                if let Some(ssid) = child.attribute("SSID").or_else(|| child.attribute("id")) {
                    ssid_map.insert(ssid.to_string(), Endpoint::State(sid));
                }
                let label_str = xml_prop(child, "labelString").unwrap_or("");
                let explicit_name = xml_prop(child, "name").unwrap_or("");
                let explicit_actions = xml_prop(child, "actions").unwrap_or("");

                let (name, actions_text) = if !explicit_name.is_empty() {
                    let act = if !explicit_actions.is_empty() {
                        explicit_actions.to_string()
                    } else if let Some((_, rest)) = label_str.split_once('\n') {
                        rest.trim().to_string()
                    } else {
                        String::new()
                    };
                    (explicit_name.to_string(), act)
                } else if let Some((first, rest)) = label_str.split_once('\n') {
                    (first.trim().to_string(), rest.trim().to_string())
                } else if !label_str.trim().is_empty() {
                    (label_str.trim().to_string(), explicit_actions.to_string())
                } else {
                    (format!("State_{}", sid), explicit_actions.to_string())
                };

                let (x, y, w, h) = xml_prop(child, "position")
                    .map(parse_rect_str)
                    .unwrap_or((60.0, 60.0, 160.0, 90.0));
                let decomp = parse_slx_decomposition(xml_prop(child, "decomposition"));
                let exec_order = xml_prop(child, "executionOrder")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or((chart.states.len() + 1) as u32);

                chart.states.push(StateNode {
                    id: sid,
                    name,
                    parent: parent_state,
                    rect: crate::model::Rect::new(x, y, w, h),
                    decomposition: decomp,
                    execution_order: exec_order,
                    actions_text,
                    breakpoint: false,
                    exit_breakpoint: false,
                    is_subchart: false,
                });

                collect_slx_elements(child, Some(sid), chart, ssid_map, raw_transitions);
            }
            "junction" => {
                let jid = chart.alloc_id();
                if let Some(ssid) = child.attribute("SSID").or_else(|| child.attribute("id")) {
                    ssid_map.insert(ssid.to_string(), Endpoint::Junction(jid));
                }
                let kind = match xml_prop(child, "type").unwrap_or("") {
                    "HISTORY_JUNCTION" | "History" => JunctionKind::History,
                    "DEEP_HISTORY_JUNCTION" | "DeepHistory" => JunctionKind::DeepHistory,
                    _ => JunctionKind::Connective,
                };
                let pos = xml_prop(child, "position")
                    .map(parse_pos_str)
                    .unwrap_or(Vec2::new(120.0, 120.0));
                chart.junctions.push(JunctionNode {
                    id: jid,
                    parent: parent_state,
                    pos,
                    kind,
                });
            }
            "transition" => {
                let src_ssid = xml_prop(child, "source")
                    .or_else(|| xml_prop(child, "srcSsid"))
                    .map(|s| s.to_string())
                    .or_else(|| {
                        child
                            .children()
                            .find(|c| c.is_element() && c.tag_name().name() == "src")
                            .and_then(|src_node| xml_prop(src_node, "SSID").map(|s| s.to_string()))
                    });
                let dst_ssid = xml_prop(child, "destination")
                    .or_else(|| xml_prop(child, "dstSsid"))
                    .map(|s| s.to_string())
                    .or_else(|| {
                        child
                            .children()
                            .find(|c| c.is_element() && c.tag_name().name() == "dst")
                            .and_then(|dst_node| xml_prop(dst_node, "SSID").map(|s| s.to_string()))
                    });
                let label = xml_prop(child, "labelString")
                    .or_else(|| xml_prop(child, "label"))
                    .unwrap_or("")
                    .to_string();
                let prio = xml_prop(child, "executionOrder")
                    .or_else(|| xml_prop(child, "priority"))
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(1);

                if let Some(dst) = dst_ssid {
                    raw_transitions.push((src_ssid, dst, label, prio));
                }
            }
            "data" => {
                let name = xml_prop(child, "name")
                    .unwrap_or("var")
                    .to_string();
                let scope = match xml_prop(child, "scope").unwrap_or("") {
                    "INPUT_DATA" | "Input" => SymbolScope::Input,
                    "OUTPUT_DATA" | "Output" => SymbolScope::Output,
                    "PARAMETER_DATA" | "Parameter" => SymbolScope::Parameter,
                    _ => SymbolScope::Local,
                };
                let data_type = match xml_prop(child, "dataType").unwrap_or("") {
                    "double" | "single" | "float" | "f64" | "f32" => DataType::Float,
                    "boolean" | "bool" => DataType::Bool,
                    _ => DataType::Int,
                };
                let init_str = xml_prop(child, "initialValue").unwrap_or("0");
                let initial_value = match data_type {
                    DataType::Float => Value::Float(init_str.parse::<f64>().unwrap_or(0.0)),
                    DataType::Int => Value::Int(init_str.parse::<i64>().unwrap_or(0)),
                    DataType::Bool => {
                        let b = matches!(init_str.trim(), "true" | "1" | "TRUE");
                        Value::Bool(b)
                    }
                };
                chart.symbols.push(Symbol {
                    name,
                    scope,
                    data_type,
                    initial_value,
                    min: None,
                    max: None,
                    array_len: None,
                    struct_type: None,
                });
            }
            "event" => {
                if let Some(name) = xml_prop(child, "name") {
                    chart.events.push(ChartEvent {
                        name: name.to_string(),
                        description: String::new(),
                    });
                }
            }
            "Children" => {
                collect_slx_elements(child, parent_state, chart, ssid_map, raw_transitions);
            }
            _ => {}
        }
    }
}

fn parse_slx_chart_node(chart_node: roxmltree::Node<'_, '_>) -> Chart {
    let mut chart = Chart::blank();
    chart.name = xml_prop(chart_node, "name")
        .unwrap_or("Imported_SLX_Chart")
        .to_string();
    chart.decomposition = parse_slx_decomposition(xml_prop(chart_node, "decomposition"));

    let mut ssid_map: HashMap<String, Endpoint> = HashMap::new();
    let mut raw_transitions: Vec<(Option<String>, String, String, u32)> = Vec::new();

    collect_slx_elements(
        chart_node,
        None,
        &mut chart,
        &mut ssid_map,
        &mut raw_transitions,
    );

    for (src_opt, dst_ssid, label, priority) in raw_transitions {
        let Some(&target) = ssid_map.get(&dst_ssid) else {
            continue;
        };
        let source = match src_opt {
            Some(ref s) if !s.is_empty() => match ssid_map.get(s) {
                Some(&ep) => Some(ep),
                None => continue,
            },
            _ => None,
        };
        let tid = chart.alloc_id();
        chart.transitions.push(Transition {
            id: tid,
            source,
            target,
            label,
            priority,
            ctrl_offset: Vec2::ZERO,
            label_offset: Vec2::ZERO,
            is_inner: false,
            breakpoint: false,
        });
    }

    chart.sanitize_loaded();
    chart
}

pub fn import_slx_all_bytes(bytes: &[u8]) -> Result<Vec<Chart>, String> {
    let xmls = extract_stateflow_xmls_from_zip(bytes)?;
    let mut charts = Vec::new();
    let mut skipped_eml = 0usize;
    for xml in &xmls {
        let doc = roxmltree::Document::parse(xml)
            .map_err(|e| format!("Failed to parse Stateflow XML: {}", e))?;
        for chart_node in doc
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "chart")
        {
            if xml_prop(chart_node, "type") == Some("EML_CHART") {
                skipped_eml += 1;
                continue;
            }
            charts.push(parse_slx_chart_node(chart_node));
        }
    }
    if charts.is_empty() {
        if skipped_eml > 0 {
            return Err(
                "This .slx file only contains MATLAB Function blocks (EML_CHART) and no Stateflow statecharts"
                    .to_string(),
            );
        }
        return Err("No <chart> element found in Stateflow XML".to_string());
    }
    Ok(charts)
}

pub fn import_slx_all_file(path: &Path) -> Result<Vec<Chart>, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    import_slx_all_bytes(&bytes)
}

pub fn import_slx_bytes(bytes: &[u8]) -> Result<Chart, String> {
    import_slx_all_bytes(bytes)?
        .into_iter()
        .next()
        .ok_or_else(|| "No <chart> element found in Stateflow XML".to_string())
}

pub fn import_slx_file(path: &Path) -> Result<Chart, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
    import_slx_bytes(&bytes)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a minimal valid uncompressed (method 0 STORE) ZIP archive containing
/// `simulink/stateflow.xml` so `.slx` import can be tested end-to-end.
pub fn build_synthetic_slx_bytes(xml: &str) -> Vec<u8> {
    let name = b"simulink/stateflow.xml";
    let data = xml.as_bytes();
    let crc = crc32_ieee(data);
    let size = data.len() as u32;
    let name_len = name.len() as u16;

    let mut out = Vec::new();
    let local_offset = out.len() as u32;

    // Local file header (30 bytes + name)
    out.extend_from_slice(b"PK\x03\x04");
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&0u16.to_le_bytes()); // method = 0 (STORE)
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(name);
    out.extend_from_slice(data);

    // Central directory header (46 bytes + name)
    let cd_offset = out.len() as u32;
    out.extend_from_slice(b"PK\x01\x02");
    out.extend_from_slice(&20u16.to_le_bytes()); // version made by
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // flags
    out.extend_from_slice(&0u16.to_le_bytes()); // method = 0
    out.extend_from_slice(&0u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0u16.to_le_bytes()); // mod date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // extra len
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
    out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
    out.extend_from_slice(&local_offset.to_le_bytes());
    out.extend_from_slice(name);

    let cd_size = (out.len() as u32) - cd_offset;

    // End of central directory (22 bytes)
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
    out.extend_from_slice(&1u16.to_le_bytes()); // total entries
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    out
}

// ============================================================================
// Simulink .slx Stateflow XML Exporter
// ============================================================================

fn slx_decomposition_str(d: Decomposition) -> &'static str {
    match d {
        Decomposition::Parallel => "PARALLEL_AND",
        Decomposition::Exclusive => "EXCLUSIVE_OR",
    }
}

fn slx_state_type_str(d: Decomposition) -> &'static str {
    match d {
        Decomposition::Parallel => "AND_STATE",
        Decomposition::Exclusive => "OR_STATE",
    }
}

fn emit_slx_children(
    chart: &Chart,
    parent: Option<StateId>,
    ssid_map: &HashMap<Endpoint, u64>,
    next_ssid: &mut u64,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);
    let mut child_states: Vec<&StateNode> = chart
        .states
        .iter()
        .filter(|s| s.parent == parent)
        .collect();
    child_states.sort_by_key(|s| (s.execution_order, s.id));

    let child_junctions: Vec<&JunctionNode> = chart
        .junctions
        .iter()
        .filter(|j| j.parent == parent)
        .collect();

    let child_transitions: Vec<&Transition> = chart
        .transitions
        .iter()
        .filter(|t| {
            let owner = t
                .source
                .and_then(|src| chart.endpoint_parent(src))
                .or_else(|| chart.endpoint_parent(t.target));
            owner == parent
        })
        .collect();

    let child_notes: Vec<&NoteNode> = chart
        .notes
        .iter()
        .filter(|n| n.parent == parent)
        .collect();

    let has_data_or_events =
        parent.is_none() && (!chart.symbols.is_empty() || !chart.events.is_empty());

    if child_states.is_empty()
        && child_junctions.is_empty()
        && child_transitions.is_empty()
        && child_notes.is_empty()
        && !has_data_or_events
    {
        return;
    }

    let _ = writeln!(out, "{}<Children>", pad);
    let c_pad = "  ".repeat(indent + 1);
    let p_pad = "  ".repeat(indent + 2);

    for st in child_states {
        let ssid = ssid_map[&Endpoint::State(st.id)];
        let label_str = if st.actions_text.trim().is_empty() {
            st.name.clone()
        } else {
            format!("{}\n{}", st.name, st.actions_text.trim())
        };

        let _ = writeln!(out, "{}<state SSID=\"{}\">", c_pad, ssid);
        let _ = writeln!(
            out,
            "{}<P Name=\"labelString\">{}</P>",
            p_pad,
            xml_escape(&label_str)
        );
        let _ = writeln!(
            out,
            "{}<P Name=\"position\">[{:.1} {:.1} {:.1} {:.1}]</P>",
            p_pad, st.rect.x, st.rect.y, st.rect.w, st.rect.h
        );
        let _ = writeln!(
            out,
            "{}<P Name=\"type\">{}</P>",
            p_pad,
            slx_state_type_str(st.decomposition)
        );
        let _ = writeln!(
            out,
            "{}<P Name=\"decomposition\">{}</P>",
            p_pad,
            slx_decomposition_str(st.decomposition)
        );
        let _ = writeln!(
            out,
            "{}<P Name=\"executionOrder\">{}</P>",
            p_pad, st.execution_order
        );

        emit_slx_children(chart, Some(st.id), ssid_map, next_ssid, indent + 2, out);
        let _ = writeln!(out, "{}</state>", c_pad);
    }

    for note in child_notes {
        let nid = *next_ssid;
        *next_ssid += 1;
        let _ = writeln!(out, "{}<state SSID=\"{}\">", c_pad, nid);
        let _ = writeln!(
            out,
            "{}<P Name=\"labelString\">{}</P>",
            p_pad,
            xml_escape(&note.text)
        );
        let _ = writeln!(
            out,
            "{}<P Name=\"position\">[{:.1} {:.1} {:.1} {:.1}]</P>",
            p_pad, note.rect.x, note.rect.y, note.rect.w, note.rect.h
        );
        let _ = writeln!(out, "{}<P Name=\"type\">GROUP_STATE</P>", p_pad);
        let _ = writeln!(out, "{}</state>", c_pad);
    }

    for j in child_junctions {
        let ssid = ssid_map[&Endpoint::Junction(j.id)];
        let jtype = match j.kind {
            JunctionKind::Connective => "CONNECTIVE_JUNCTION",
            JunctionKind::History => "HISTORY_JUNCTION",
            JunctionKind::DeepHistory => "DEEP_HISTORY_JUNCTION",
        };
        let _ = writeln!(out, "{}<junction SSID=\"{}\">", c_pad, ssid);
        let _ = writeln!(out, "{}<P Name=\"type\">{}</P>", p_pad, jtype);
        let _ = writeln!(
            out,
            "{}<P Name=\"position\">[{:.1} {:.1} 14 14]</P>",
            p_pad, j.pos.x, j.pos.y
        );
        let _ = writeln!(out, "{}</junction>", c_pad);
    }

    for t in child_transitions {
        let Some(&dst_ssid) = ssid_map.get(&t.target) else {
            continue;
        };
        let src_ssid = match t.source {
            Some(src) => match ssid_map.get(&src) {
                Some(&id) => Some(id),
                None => continue,
            },
            None => None,
        };
        let tid = *next_ssid;
        *next_ssid += 1;

        let _ = writeln!(out, "{}<transition SSID=\"{}\">", c_pad, tid);
        if !t.label.is_empty() {
            let _ = writeln!(
                out,
                "{}<P Name=\"labelString\">{}</P>",
                p_pad,
                xml_escape(&t.label)
            );
        }
        let _ = writeln!(
            out,
            "{}<P Name=\"executionOrder\">{}</P>",
            p_pad, t.priority
        );
        if let Some(s_id) = src_ssid {
            let _ = writeln!(out, "{}<src>", p_pad);
            let _ = writeln!(out, "{}  <P Name=\"SSID\">{}</P>", p_pad, s_id);
            let _ = writeln!(out, "{}</src>", p_pad);
        }
        let _ = writeln!(out, "{}<dst>", p_pad);
        let _ = writeln!(out, "{}  <P Name=\"SSID\">{}</P>", p_pad, dst_ssid);
        let _ = writeln!(out, "{}</dst>", p_pad);
        let _ = writeln!(out, "{}</transition>", c_pad);
    }

    if parent.is_none() {
        for sym in &chart.symbols {
            let did = *next_ssid;
            *next_ssid += 1;
            let scope_str = match sym.scope {
                SymbolScope::Input => "INPUT_DATA",
                SymbolScope::Output => "OUTPUT_DATA",
                SymbolScope::Parameter => "PARAMETER_DATA",
                SymbolScope::Local => "LOCAL_DATA",
            };
            let dtype_str = match sym.data_type {
                DataType::Float => "double",
                DataType::Bool => "boolean",
                DataType::Int => "int32",
            };
            let init_str = match sym.initial_value {
                Value::Float(v) => format!("{}", v),
                Value::Int(v) => format!("{}", v),
                Value::Bool(v) => {
                    if v {
                        "true".to_string()
                    } else {
                        "false".to_string()
                    }
                }
            };
            let _ = writeln!(
                out,
                "{}<data SSID=\"{}\" name=\"{}\">",
                c_pad,
                did,
                xml_escape(&sym.name)
            );
            let _ = writeln!(out, "{}<P Name=\"scope\">{}</P>", p_pad, scope_str);
            let _ = writeln!(out, "{}<P Name=\"dataType\">{}</P>", p_pad, dtype_str);
            let _ = writeln!(out, "{}<P Name=\"initialValue\">{}</P>", p_pad, init_str);
            let _ = writeln!(out, "{}</data>", c_pad);
        }

        for ev in &chart.events {
            let eid = *next_ssid;
            *next_ssid += 1;
            let _ = writeln!(
                out,
                "{}<event SSID=\"{}\" name=\"{}\"/>",
                c_pad,
                eid,
                xml_escape(&ev.name)
            );
        }
    }

    let _ = writeln!(out, "{}</Children>", pad);
}

fn emit_slx_chart(chart: &Chart, next_ssid: &mut u64, indent: usize, xml: &mut String) {
    let pad = "  ".repeat(indent);
    let p_pad = "  ".repeat(indent + 1);
    let mut ssid_map: HashMap<Endpoint, u64> = HashMap::new();

    let chart_ssid = *next_ssid;
    *next_ssid += 1;

    for st in &chart.states {
        ssid_map.insert(Endpoint::State(st.id), *next_ssid);
        *next_ssid += 1;
    }
    for j in &chart.junctions {
        ssid_map.insert(Endpoint::Junction(j.id), *next_ssid);
        *next_ssid += 1;
    }

    let _ = writeln!(
        xml,
        "{}<chart SSID=\"{}\" id=\"{}\" name=\"{}\">",
        pad,
        chart_ssid,
        chart_ssid,
        xml_escape(&chart.name)
    );
    let _ = writeln!(
        xml,
        "{}<P Name=\"name\">{}</P>",
        p_pad,
        xml_escape(&chart.name)
    );
    let _ = writeln!(
        xml,
        "{}<P Name=\"decomposition\">{}</P>",
        p_pad,
        slx_decomposition_str(chart.decomposition)
    );

    emit_slx_children(chart, None, &ssid_map, next_ssid, indent + 1, xml);

    let _ = writeln!(xml, "{}</chart>", pad);
}

/// Generates Simulink `simulink/stateflow.xml` containing all provided charts and packages
/// it into a `.slx` ZIP archive.
pub fn export_slx_all_bytes(charts: &[&Chart]) -> Vec<u8> {
    let mut next_ssid = 1u64;
    let machine_id = next_ssid;
    next_ssid += 1;

    let mut xml = String::with_capacity(4096 * charts.len().max(1));
    let _ = writeln!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    let _ = writeln!(xml, "<Stateflow>");
    let _ = writeln!(xml, "  <machine id=\"{}\">", machine_id);
    let _ = writeln!(xml, "    <Children>");

    for chart in charts {
        emit_slx_chart(chart, &mut next_ssid, 3, &mut xml);
    }

    let _ = writeln!(xml, "    </Children>");
    let _ = writeln!(xml, "  </machine>");
    let _ = writeln!(xml, "</Stateflow>");

    build_synthetic_slx_bytes(&xml)
}

/// Writes a `.slx` ZIP archive containing all provided charts in `simulink/stateflow.xml`.
pub fn export_slx_all_file(charts: &[&Chart], path: &Path) -> Result<(), String> {
    if charts.is_empty() {
        return Err("No charts selected for .slx export".to_string());
    }
    let bytes = export_slx_all_bytes(charts);
    std::fs::write(path, bytes).map_err(|e| format!("Failed to write {}: {}", path.display(), e))
}

/// Generates Simulink `simulink/stateflow.xml` and packages it into a valid `.slx` ZIP archive.
pub fn export_slx_bytes(chart: &Chart) -> Vec<u8> {
    export_slx_all_bytes(&[chart])
}

/// Writes a `.slx` ZIP archive containing `simulink/stateflow.xml` to `path`.
pub fn export_slx_file(chart: &Chart, path: &Path) -> Result<(), String> {
    export_slx_all_file(&[chart], path)
}

// ============================================================================
// W3C SCXML 1.0 Exporter
// ============================================================================

fn sanitize_xml_id(raw: &str, fallback_prefix: &str, id: u64, used: &mut HashSet<String>) -> String {
    let mut base: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if base.is_empty() || !base.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        base = format!("{}_{}", fallback_prefix, id);
    }
    let candidate = if used.contains(&base) {
        format!("{}_{}", base, id)
    } else {
        base
    };
    let mut final_id = candidate.clone();
    let mut suffix = 1u64;
    while used.contains(&final_id) {
        final_id = format!("{}_{}", candidate, suffix);
        suffix += 1;
    }
    used.insert(final_id.clone());
    final_id
}

fn scxml_fmt_expr(expr: &crate::lang::Expr) -> String {
    use crate::lang::{BinOp, Expr, UnOp};
    match expr {
        Expr::Number(v) => format!("{}", v),
        Expr::Int(v) => format!("{}", v),
        Expr::Bool(v) => format!("{}", v),
        Expr::Ident(name) => name.clone(),
        Expr::Unary { op, expr } => match op {
            UnOp::Neg => format!("-({})", scxml_fmt_expr(expr)),
            UnOp::Not => format!("!({})", scxml_fmt_expr(expr)),
        },
        Expr::Binary { op, lhs, rhs } => {
            let op_str = match op {
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "/",
                BinOp::Mod => "%",
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
            };
            format!("{} {} {}", scxml_fmt_expr(lhs), op_str, scxml_fmt_expr(rhs))
        }
        Expr::Call { name, args } => {
            let args_str: Vec<String> = args.iter().map(scxml_fmt_expr).collect();
            format!("{}({})", name, args_str.join(", "))
        }
        Expr::Index(base, idx) => format!("{}[{}]", scxml_fmt_expr(base), scxml_fmt_expr(idx)),
        Expr::Field(base, field) => format!("{}.{}", scxml_fmt_expr(base), field),
    }
}

fn scxml_assign_rhs(lhs: &str, op: crate::lang::AssignOp, rhs: &str) -> String {
    use crate::lang::AssignOp;
    match op {
        AssignOp::Set => rhs.to_string(),
        AssignOp::AddSet => format!("{} + ({})", lhs, rhs),
        AssignOp::SubSet => format!("{} - ({})", lhs, rhs),
        AssignOp::MulSet => format!("{} * ({})", lhs, rhs),
        AssignOp::DivSet => format!("{} / ({})", lhs, rhs),
    }
}

fn scxml_emit_stmts(stmts: &[crate::lang::Stmt], indent: usize, out: &mut String) {
    use crate::lang::Stmt;
    let pad = "  ".repeat(indent);
    for stmt in stmts {
        match stmt {
            Stmt::Assign { target, op, expr } => {
                let rhs = scxml_fmt_expr(expr);
                let expr_str = scxml_assign_rhs(target, *op, &rhs);
                let _ = writeln!(
                    out,
                    "{}<assign location=\"{}\" expr=\"{}\"/>",
                    pad,
                    xml_escape(target),
                    xml_escape(&expr_str)
                );
            }
            Stmt::IndexAssign {
                name,
                index,
                op,
                value,
            } => {
                let loc = format!("{}[{}]", name, scxml_fmt_expr(index));
                let rhs = scxml_fmt_expr(value);
                let expr_str = scxml_assign_rhs(&loc, *op, &rhs);
                let _ = writeln!(
                    out,
                    "{}<assign location=\"{}\" expr=\"{}\"/>",
                    pad,
                    xml_escape(&loc),
                    xml_escape(&expr_str)
                );
            }
            Stmt::FieldAssign {
                target,
                field,
                op,
                value,
            } => {
                let loc = format!("{}.{}", target, field);
                let rhs = scxml_fmt_expr(value);
                let expr_str = scxml_assign_rhs(&loc, *op, &rhs);
                let _ = writeln!(
                    out,
                    "{}<assign location=\"{}\" expr=\"{}\"/>",
                    pad,
                    xml_escape(&loc),
                    xml_escape(&expr_str)
                );
            }
            Stmt::Inc(target) => {
                let _ = writeln!(
                    out,
                    "{}<assign location=\"{}\" expr=\"{} + 1\"/>",
                    pad,
                    xml_escape(target),
                    xml_escape(target)
                );
            }
            Stmt::Dec(target) => {
                let _ = writeln!(
                    out,
                    "{}<assign location=\"{}\" expr=\"{} - 1\"/>",
                    pad,
                    xml_escape(target),
                    xml_escape(target)
                );
            }
            Stmt::Call { name, args } => {
                let args_str: Vec<String> = args.iter().map(scxml_fmt_expr).collect();
                let call_str = format!("{}({})", name, args_str.join(", "));
                let _ = writeln!(out, "{}<script>{}</script>", pad, xml_escape(&call_str));
            }
            Stmt::Return(expr) => {
                let ret_str = match expr {
                    Some(e) => format!("return {}", scxml_fmt_expr(e)),
                    None => "return".to_string(),
                };
                let _ = writeln!(out, "{}<script>{}</script>", pad, xml_escape(&ret_str));
            }
        }
    }
}

fn scxml_emit_transitions_for(
    chart: &Chart,
    source: Endpoint,
    id_map: &HashMap<Endpoint, String>,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);
    let mut outgoing: Vec<&Transition> = chart
        .transitions
        .iter()
        .filter(|t| t.source == Some(source))
        .collect();
    outgoing.sort_by_key(|t| (t.priority, t.id));

    for t in outgoing {
        let Some(target_id) = id_map.get(&t.target) else {
            continue;
        };
        let (event, cond, cond_action, trans_action) =
            crate::lang::split_transition_label_parts(&t.label);

        let mut attrs = String::new();
        if let Some(ev) = event {
            let _ = write!(attrs, " event=\"{}\"", xml_escape(&ev));
        }
        if let Some(c) = cond {
            let _ = write!(attrs, " cond=\"{}\"", xml_escape(&c));
        }
        let _ = write!(attrs, " target=\"{}\"", xml_escape(target_id));

        let mut action_parts = Vec::new();
        if let Some(ca) = cond_action {
            action_parts.push(ca);
        }
        if let Some(ta) = trans_action {
            action_parts.push(ta);
        }

        if action_parts.is_empty() {
            let _ = writeln!(out, "{}<transition{}/>", pad, attrs);
        } else {
            let _ = writeln!(out, "{}<transition{}>", pad, attrs);
            let combined = action_parts.join("; ");
            if let Ok(stmts) = crate::lang::parse_stmts(&combined) {
                scxml_emit_stmts(&stmts, indent + 1, out);
            } else {
                let _ = writeln!(
                    out,
                    "{}  <script>{}</script>",
                    pad,
                    xml_escape(&combined)
                );
            }
            let _ = writeln!(out, "{}</transition>", pad);
        }
    }
}

fn scxml_initial_for(
    chart: &Chart,
    parent: Option<StateId>,
    id_map: &HashMap<Endpoint, String>,
) -> Option<String> {
    if let Some(t) = chart.default_transitions_for(parent).first() {
        if let Some(id) = id_map.get(&t.target) {
            return Some(id.clone());
        }
    }
    chart
        .children_of(parent)
        .first()
        .and_then(|&cid| id_map.get(&Endpoint::State(cid)).cloned())
}

fn scxml_emit_children(
    chart: &Chart,
    parent: Option<StateId>,
    id_map: &HashMap<Endpoint, String>,
    indent: usize,
    out: &mut String,
) {
    let pad = "  ".repeat(indent);

    // Child states
    for cid in chart.children_of(parent) {
        let Some(st) = chart.state(cid) else {
            continue;
        };
        let Some(scxml_id) = id_map.get(&Endpoint::State(st.id)) else {
            continue;
        };
        let tag = match st.decomposition {
            Decomposition::Parallel => "parallel",
            Decomposition::Exclusive => "state",
        };
        let initial_attr = if st.decomposition == Decomposition::Exclusive {
            scxml_initial_for(chart, Some(st.id), id_map)
                .map(|id| format!(" initial=\"{}\"", xml_escape(&id)))
                .unwrap_or_default()
        } else {
            String::new()
        };

        let _ = writeln!(
            out,
            "{}<{} id=\"{}\"{}>",
            pad,
            tag,
            xml_escape(scxml_id),
            initial_attr
        );

        // State entry / exit actions
        if !st.actions_text.trim().is_empty() {
            if let Ok(parsed) = crate::lang::parse_state_actions(&st.actions_text) {
                if !parsed.entry.is_empty() {
                    let _ = writeln!(out, "{}  <onentry>", pad);
                    scxml_emit_stmts(&parsed.entry, indent + 2, out);
                    let _ = writeln!(out, "{}  </onentry>", pad);
                }
                if !parsed.exit.is_empty() {
                    let _ = writeln!(out, "{}  <onexit>", pad);
                    scxml_emit_stmts(&parsed.exit, indent + 2, out);
                    let _ = writeln!(out, "{}  </onexit>", pad);
                }
            } else {
                let _ = writeln!(out, "{}  <onentry>", pad);
                let _ = writeln!(
                    out,
                    "{}    <script>{}</script>",
                    pad,
                    xml_escape(st.actions_text.trim())
                );
                let _ = writeln!(out, "{}  </onentry>", pad);
            }
        }

        // Outgoing transitions from this state
        scxml_emit_transitions_for(chart, Endpoint::State(st.id), id_map, indent + 1, out);

        // Nested children (states & junctions)
        scxml_emit_children(chart, Some(st.id), id_map, indent + 1, out);

        let _ = writeln!(out, "{}</{}>", pad, tag);
    }

    // Child junctions
    for j in &chart.junctions {
        if j.parent != parent {
            continue;
        }
        let Some(jid) = id_map.get(&Endpoint::Junction(j.id)) else {
            continue;
        };
        match j.kind {
            JunctionKind::History | JunctionKind::DeepHistory => {
                let in_parallel_or_root = match parent {
                    None => true,
                    Some(pid) => chart
                        .state(pid)
                        .is_some_and(|st| st.decomposition == Decomposition::Parallel),
                };
                if in_parallel_or_root {
                    continue;
                }
                let htype = if j.kind == JunctionKind::DeepHistory {
                    "deep"
                } else {
                    "shallow"
                };
                let outgoing: Vec<&Transition> = chart
                    .transitions
                    .iter()
                    .filter(|t| t.source == Some(Endpoint::Junction(j.id)))
                    .collect();
                if outgoing.is_empty() {
                    let _ = writeln!(
                        out,
                        "{}<history id=\"{}\" type=\"{}\"/>",
                        pad,
                        xml_escape(jid),
                        htype
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "{}<history id=\"{}\" type=\"{}\">",
                        pad,
                        xml_escape(jid),
                        htype
                    );
                    scxml_emit_transitions_for(
                        chart,
                        Endpoint::Junction(j.id),
                        id_map,
                        indent + 1,
                        out,
                    );
                    let _ = writeln!(out, "{}</history>", pad);
                }
            }
            JunctionKind::Connective => {
                let _ = writeln!(out, "{}<state id=\"{}\">", pad, xml_escape(jid));
                scxml_emit_transitions_for(
                    chart,
                    Endpoint::Junction(j.id),
                    id_map,
                    indent + 1,
                    out,
                );
                let _ = writeln!(out, "{}</state>", pad);
            }
        }
    }
}

fn scxml_emit_datamodel(chart: &Chart, used_ids: &mut HashSet<String>, out: &mut String) {
    if chart.symbols.is_empty() {
        return;
    }
    let _ = writeln!(out, "  <datamodel>");
    for (idx, sym) in chart.symbols.iter().enumerate() {
        let data_id = sanitize_xml_id(&sym.name, "data", idx as u64, used_ids);
        let expr = match sym.initial_value {
            Value::Float(v) => format!("{}", v),
            Value::Int(v) => format!("{}", v),
            Value::Bool(v) => format!("{}", v),
        };
        let _ = writeln!(
            out,
            "    <data id=\"{}\" expr=\"{}\"/>",
            xml_escape(&data_id),
            xml_escape(&expr)
        );
    }
    let _ = writeln!(out, "  </datamodel>");
}

/// Exports the chart as a W3C SCXML 1.0 XML document.
pub fn export_scxml(chart: &Chart) -> String {
    let mut used_ids: HashSet<String> = HashSet::new();
    let mut id_map: HashMap<Endpoint, String> = HashMap::new();

    for st in &chart.states {
        let scxml_id = sanitize_xml_id(&st.name, "State", st.id, &mut used_ids);
        id_map.insert(Endpoint::State(st.id), scxml_id);
    }
    for j in &chart.junctions {
        let prefix = match j.kind {
            JunctionKind::Connective => "J",
            JunctionKind::History | JunctionKind::DeepHistory => "H",
        };
        let raw = format!("{}_{}", prefix, j.id);
        let scxml_id = sanitize_xml_id(&raw, prefix, j.id, &mut used_ids);
        id_map.insert(Endpoint::Junction(j.id), scxml_id);
    }

    let mut out = String::with_capacity(2048);
    let _ = writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>");

    if chart.decomposition == Decomposition::Parallel {
        let parallel_id = sanitize_xml_id(
            &format!("{}_parallel", chart.name),
            "Parallel",
            0,
            &mut used_ids,
        );
        let _ = writeln!(
            out,
            "<scxml version=\"1.0\" xmlns=\"http://www.w3.org/2005/07/scxml\" name=\"{}\" initial=\"{}\">",
            xml_escape(&chart.name),
            xml_escape(&parallel_id)
        );
        scxml_emit_datamodel(chart, &mut used_ids, &mut out);
        let _ = writeln!(out, "  <parallel id=\"{}\">", xml_escape(&parallel_id));
        scxml_emit_children(chart, None, &id_map, 2, &mut out);
        let _ = writeln!(out, "  </parallel>");
    } else {
        let initial_attr = scxml_initial_for(chart, None, &id_map)
            .map(|id| format!(" initial=\"{}\"", xml_escape(&id)))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "<scxml version=\"1.0\" xmlns=\"http://www.w3.org/2005/07/scxml\" name=\"{}\"{}>",
            xml_escape(&chart.name),
            initial_attr
        );
        scxml_emit_datamodel(chart, &mut used_ids, &mut out);
        scxml_emit_children(chart, None, &id_map, 1, &mut out);
    }

    let _ = writeln!(out, "</scxml>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_all_charts_from_multi_chart_slx() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Stateflow>
  <machine id="1">
    <Children>
      <chart id="2">
        <P Name="name">ChartAlpha</P>
        <Children>
          <state SSID="1"><P Name="labelString">Idle</P></state>
        </Children>
      </chart>
      <chart id="3">
        <P Name="name">ChartBeta</P>
        <Children>
          <state SSID="1"><P Name="labelString">Init</P></state>
          <state SSID="2"><P Name="labelString">Active</P></state>
        </Children>
      </chart>
    </Children>
  </machine>
</Stateflow>"#;
        let slx = build_synthetic_slx_bytes(xml);
        let charts = import_slx_all_bytes(&slx).expect("should parse both charts");
        assert_eq!(charts.len(), 2);
        assert_eq!(charts[0].name, "ChartAlpha");
        assert_eq!(charts[0].states.len(), 1);
        assert_eq!(charts[1].name, "ChartBeta");
        assert_eq!(charts[1].states.len(), 2);
    }

    #[test]
    fn exports_and_reimports_multiple_charts_in_single_slx() {
        use crate::presets::{hvac_thermostat, traffic_light};

        let mut hvac = hvac_thermostat();
        let note_id = hvac.alloc_id();
        hvac.notes.push(NoteNode {
            id: note_id,
            parent: None,
            rect: crate::model::Rect::new(20.0, 20.0, 180.0, 50.0),
            text: "Control note".to_string(),
            color: 0x2a2518ff,
        });
        let traffic = traffic_light();

        let slx = export_slx_all_bytes(&[&hvac, &traffic]);
        let imported = import_slx_all_bytes(&slx).expect("should import multi-chart SLX");

        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0].name, hvac.name);
        assert_eq!(imported[0].states.len(), hvac.states.len());
        assert_eq!(imported[0].transitions.len(), hvac.transitions.len());
        assert_eq!(imported[0].symbols.len(), hvac.symbols.len());
        assert_eq!(imported[0].notes.len(), hvac.notes.len());
        assert!(imported[0].notes.iter().any(|n| n.text == "Control note"));

        assert_eq!(imported[1].name, traffic.name);
        assert_eq!(imported[1].states.len(), traffic.states.len());
        assert_eq!(imported[1].transitions.len(), traffic.transitions.len());
        assert_eq!(imported[1].junctions.len(), traffic.junctions.len());
    }
}
