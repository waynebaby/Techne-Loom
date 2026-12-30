//! All four renderings use the same owning group edges and semantic classes.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
#[derive(Clone, Copy)]
struct Style {
    key: &'static str,
    icon: &'static str,
    title: &'static str,
    palette: &'static str,
}
const STYLES: [Style; 10] = [
    Style {
        key: "ai",
        icon: "🔎",
        title: "AI",
        palette: "fill:#dcfce7,stroke:#16a34a,color:#14532d",
    },
    Style {
        key: "tool",
        icon: "⚙️",
        title: "Code/Tool",
        palette: "fill:#dbeafe,stroke:#2563eb,color:#1e3a8a",
    },
    Style {
        key: "branch",
        icon: "❓",
        title: "Conditional branch",
        palette: "fill:#fef3c7,stroke:#a16207,color:#713f12",
    },
    Style {
        key: "optional",
        icon: "💬",
        title: "Optional user choice",
        palette: "fill:#fef3c7,stroke:#d97706,color:#78350f",
    },
    Style {
        key: "required",
        icon: "🚧",
        title: "Required user input",
        palette: "fill:#fee2e2,stroke:#dc2626,color:#7f1d1d",
    },
    Style {
        key: "gate",
        icon: "📜",
        title: "Gate",
        palette: "fill:#f8fafc,stroke:#94a3b8,color:#334155",
    },
    Style {
        key: "completion",
        icon: "✅",
        title: "Completion",
        palette: "fill:#dcfce7,stroke:#15803d,color:#14532d",
    },
    Style {
        key: "intake",
        icon: "🧭",
        title: "Intake / navigation",
        palette: "fill:#e0f2fe,stroke:#0284c7",
    },
    Style {
        key: "blocked",
        icon: "🚧",
        title: "Blocked / boundary",
        palette: "fill:#fee2e2,stroke:#dc2626",
    },
    Style {
        key: "default",
        icon: "",
        title: "Other",
        palette: "fill:#f9fafb,stroke:#9ca3af,color:#374151",
    },
];
const CURRENT: &str = "stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round";
impl Style {
    fn label(&self, name: &str) -> String {
        format!("{} {name}", self.icon).trim_start().to_owned()
    }
    fn semantic(&self) -> &'static str {
        if self.key == "tool" {
            "Runtime / tool"
        } else {
            self.title
        }
    }
}
fn clean_id(id: &str, legacy: bool) -> String {
    let mut name = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || (!legacy && c == '.') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    if name.is_empty() || name == "end" || name.starts_with("legend_") || name.starts_with("phase_")
    {
        name.insert_str(0, "node_")
    }
    name
}
fn unique(base: String, ids: &mut BTreeSet<String>) -> String {
    if ids.insert(base.clone()) {
        return base;
    }
    for i in 1.. {
        let candidate = format!("{base}_{i}");
        if ids.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!()
}
fn md(text: &str) -> String {
    let mut result = String::new();
    for c in text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
    {
        if "\\[]()!`*_~|".contains(c) {
            result.push('\\');
        }
        match c {
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            _ => result.push(c),
        }
    }
    if result.is_empty() {
        "Not provided".into()
    } else {
        result
    }
}
struct State<'a> {
    name: &'a str,
    id: String,
    phase: &'a str,
    description: &'a str,
    style: Style,
    active: bool,
}
struct Edge<'a> {
    from: &'a str,
    name: &'a str,
    to: &'a str,
}
pub(super) struct Graph<'a> {
    states: BTreeMap<&'a str, State<'a>>,
    edges: Vec<Edge<'a>>,
    agent: bool,
}
fn outgoing(state: &Value) -> impl Iterator<Item = &str> {
    state["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["transitionIds"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
}
impl<'a> Graph<'a> {
    pub(super) fn new(w: &'a Value, module: &str) -> Self {
        let agent = module == "agent";
        let completed = matches!(w["status"].as_str(), Some("succeeded" | "completed"));
        let current = w["currentNodeId"]
            .as_str()
            .or_else(|| w["current_node_id"].as_str())
            .unwrap_or("");
        let legacy = agent
            && !w["nodes"].is_object()
            && (w["current_node_id"].is_string()
                || w["status"] == "drafting"
                || w["objective"].is_string());
        let has_pending = ["pendingRequirements", "pending_requirements"]
            .iter()
            .any(|key| w[key].as_array().is_some_and(|v| !v.is_empty()));
        let mut states = BTreeMap::new();
        let mut edges = Vec::new();
        let mut ids = BTreeSet::new();
        let nodes = &w["nodes"];
        for (key, node) in nodes
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| v["$kind"] == "state")
        {
            let step = outgoing(node).find_map(|tid| nodes.get(tid));
            let style = if w["endNodeId"] == *key {
                6
            } else if (w["status"] == "blocked" || w["status"] == "waitingExternal")
                && key == current
            {
                8
            } else if let Some(tr) = step {
                match tr["stepKind"].as_str() {
                    Some("modelThink" | "subagentCall" | "plan") => 0,
                    Some(
                        "toolCall" | "mcpCall" | "memoryRead" | "memoryWrite" | "artifactEmit",
                    ) => 1,
                    Some("conditionBranch") if tr["ownedInputMode"] == "user" => 3,
                    Some("conditionBranch") => 2,
                    Some("askUser") => 4,
                    Some("stateUpdate") => 5,
                    Some("waitResume") => 8,
                    _ => 9,
                }
            } else {
                5
            };
            states.insert(
                key.as_str(),
                State {
                    name: node["name"].as_str().unwrap_or(key),
                    id: unique(clean_id(key, false), &mut ids),
                    phase: node["workflowPhase"].as_str().unwrap_or(""),
                    description: node["description"].as_str().unwrap_or(""),
                    style: STYLES[style],
                    active: key == current,
                },
            );
            for tid in outgoing(node) {
                let tr = &nodes[tid];
                if let Some(to) = tr["targetNodeId"].as_str()
                    && nodes[to]["$kind"] == "state"
                {
                    edges.push(Edge {
                        from: key,
                        name: tr["name"].as_str().unwrap_or(tid),
                        to,
                    });
                }
            }
        }
        if states.is_empty() && !current.is_empty() {
            let name = if legacy && completed {
                "state.completed"
            } else {
                current
            };
            if legacy && name != "state.start" {
                states.insert(
                    "state.start",
                    State {
                        name: "state.start",
                        id: "state_start".into(),
                        phase: "",
                        description: "",
                        style: STYLES[7],
                        active: false,
                    },
                );
                edges.push(Edge {
                    from: "state.start",
                    name: w["lastTransitionId"]
                        .as_str()
                        .or_else(|| w["last_transition_id"].as_str())
                        .unwrap_or(""),
                    to: name,
                });
            }
            states.insert(
                name,
                State {
                    name,
                    id: clean_id(name, legacy),
                    phase: "",
                    description: "",
                    style: STYLES[if completed {
                        6
                    } else if w["status"] == "blocked" || legacy && has_pending {
                        8
                    } else {
                        7
                    }],
                    active: !completed,
                },
            );
        }
        Self {
            states,
            edges,
            agent,
        }
    }
    pub(super) fn mermaid(&self) -> String {
        let mut output = String::from("```mermaid\n\nflowchart TD\n");
        if self.states.is_empty() {
            output.push_str("  empty[\"Workflow has no nodes\"]\n");
        }
        let mut lanes: BTreeMap<&str, Vec<&State<'_>>> = BTreeMap::new();
        for state in self.states.values() {
            lanes.entry(state.phase).or_default().push(state);
        }
        let mut used = BTreeSet::new();
        for (phase, states) in lanes {
            if !phase.is_empty() {
                let id = unique(
                    format!("phase_{}", clean_id(&phase.to_ascii_lowercase(), true)),
                    &mut used,
                );
                writeln!(output, "  subgraph {id}[\"{}\"]", label_escape(phase)).unwrap();
            }
            for s in states {
                writeln!(
                    output,
                    "    {}[\"{}\"]",
                    s.id,
                    label_escape(&s.style.label(s.name))
                )
                .unwrap();
            }
            if !phase.is_empty() {
                output.push_str("  end\n");
            }
        }
        for e in &self.edges {
            if e.name.is_empty() {
                writeln!(
                    output,
                    "  {} --> {}",
                    self.states[e.from].id, self.states[e.to].id
                )
                .unwrap();
                continue;
            }
            writeln!(
                output,
                "  {} -->|{}| {}",
                self.states[e.from].id,
                label_escape(e.name),
                self.states[e.to].id
            )
            .unwrap();
        }
        output.push_str("  subgraph legend[Legend]\n");
        for s in STYLES {
            writeln!(output, "    legend_{}[\"{}\"]", s.key, s.label(s.title)).unwrap();
        }
        output.push_str("  end\n");
        for s in STYLES {
            writeln!(
                output,
                "  style legend_{} {},stroke-width:1px",
                s.key, s.palette
            )
            .unwrap();
        }
        for s in self.states.values() {
            writeln!(
                output,
                "  style {} {},stroke-width:1px",
                s.id, s.style.palette
            )
            .unwrap();
            if s.active {
                let fill = if !self.agent {
                    ""
                } else if s.style.key == "blocked" {
                    "fill:#fee2e2,"
                } else {
                    "fill:#fff7ed,"
                };
                writeln!(output, "  style {} {fill}{CURRENT}", s.id).unwrap();
            }
        }
        output.push_str("\n```\n\n");
        if self.agent {
            return output;
        }
        output.push_str("## Workflow Business Summary / 工作流业务说明\n\n| Phase | State | Description |\n|---|---|---|\n");
        for s in self.states.values() {
            writeln!(
                output,
                "| {} | {} | {} |",
                md(s.phase),
                md(s.name),
                md(s.description)
            )
            .unwrap();
        }
        output
    }
    fn ascii(&self) -> String {
        let mut text = String::from("Legend:\n");
        for style in STYLES {
            writeln!(text, "- {}", style.semantic()).unwrap();
        }
        for s in self.states.values() {
            writeln!(
                text,
                "{}: State {} [{}]",
                s.style.semantic(),
                s.name,
                s.style.semantic()
            )
            .unwrap();
        }
        for e in &self.edges {
            writeln!(
                text,
                "{} --{}--> {}",
                self.states[e.from].name, e.name, self.states[e.to].name
            )
            .unwrap();
        }
        text
    }
    fn svg(&self) -> String {
        let height = 48 + 30 * self.states.len();
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 880 {height}" role="img" aria-label="Workflow states"><g id="legend"><text x="12" y="24">State · Role · Phase</text></g>"#
        );
        for (i, s) in self.states.values().enumerate() {
            let y = 54 + i * 30;
            writeln!(svg,r#"<g data-semantic="{}"><text x="12" y="{y}">{}</text><text x="390" y="{y}">{}</text><text x="650" y="{y}">{}</text></g>"#,s.style.semantic(),html_escape(&s.style.label(s.name)),s.style.semantic(),html_escape(s.phase)).unwrap();
        }
        svg.push_str("</svg>");
        svg
    }
    pub(super) fn html(&self) -> String {
        let class = if self.agent { "ao-legend" } else { "wf-legend" };
        let mut html = format!("<div class=\"{class}\">");
        for s in STYLES {
            write!(html, "<span>{}</span>", s.label(s.semantic())).unwrap();
        }
        html.push_str("</div><table><thead><tr><th>State</th><th>Phase</th><th>Description</th></tr></thead><tbody>");
        for s in self.states.values() {
            writeln!(
                html,
                "<tr class=\"{}\" data-semantic=\"{}\"><td>{}</td><td>{}</td><td>{}</td></tr>",
                if s.active {
                    "wf-state-active"
                } else {
                    "wf-state"
                },
                s.style.semantic(),
                html_escape(&s.style.label(s.name)),
                html_escape(s.phase),
                html_escape(s.description)
            )
            .unwrap();
        }
        html.push_str("</tbody></table><h2>Transitions</h2><table><thead><tr><th>From</th><th>Transition</th><th>To</th></tr></thead><tbody>");
        for e in &self.edges {
            writeln!(
                html,
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(self.states[e.from].name),
                html_escape(e.name),
                html_escape(self.states[e.to].name)
            )
            .unwrap();
        }
        write!(html,"</tbody></table><details><summary>State overview</summary>{}</details><details><summary>Text view</summary><pre>{}</pre></details>",self.svg(),html_escape(&self.ascii())).unwrap();
        html
    }
}
