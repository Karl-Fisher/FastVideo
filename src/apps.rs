// Capture selected PipeWire playback nodes without moving their existing links.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

fn graph() -> Result<Vec<Value>> {
    let output = Command::new("pw-dump")
        .args(["-N", "-i", "0"])
        .output()
        .context("pw-dump")?;
    ensure!(output.status.success(), "PipeWire");
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn name(node: &Value) -> Option<&str> {
    let p = &node["info"]["props"];
    if p["media.class"] != "Stream/Output/Audio" {
        return None;
    }
    p["application.name"]
        .as_str()
        .or_else(|| p["node.name"].as_str())
        .filter(|s| !s.is_empty())
}

pub fn available() -> Result<Vec<String>> {
    let nodes = graph()?;
    Ok(nodes
        .iter()
        .filter_map(name)
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

fn connect(nodes: &[Value], routes: &[(String, String)]) -> Result<usize> {
    let mut matched = 0;
    for (app, target) in routes {
        let inputs = nodes.iter().find(|n| {
            n["info"]["props"]["node.name"] == target.as_str()
                && n["type"] == "PipeWire:Interface:Node"
        });
        let Some(input) = inputs else { continue };
        let outputs: Vec<_> = nodes
            .iter()
            .filter(|n| name(n) == Some(app))
            .map(|n| &n["id"])
            .collect();
        let mut dest = BTreeMap::new();
        let mut sources = vec![];
        for port in nodes
            .iter()
            .filter(|n| n["type"] == "PipeWire:Interface:Port")
        {
            let p = &port["info"]["props"];
            let Some(ch) = p["audio.channel"].as_str() else {
                continue;
            };
            let Some(id) = port["id"].as_u64() else {
                continue;
            };
            if p["node.id"] == input["id"] && p["port.direction"] == "in" {
                dest.insert(ch, id);
            } else if outputs.contains(&&p["node.id"]) && p["port.direction"] == "out" {
                sources.push((ch, id));
            }
        }
        let mut linked = false;
        for (ch, source) in sources {
            for (&channel, &port) in &dest {
                if ch != channel && !matches!(ch, "MONO" | "FC") {
                    continue;
                }
                let exists = nodes.iter().any(|n| {
                    n["info"]["output-port-id"] == source && n["info"]["input-port-id"] == port
                });
                if !exists {
                    let result = Command::new("pw-link")
                        .args([source.to_string(), port.to_string()])
                        .output()
                        .context("pw-link")?;
                    if !result.status.success() {
                        continue;
                    }
                }
                linked = true;
            }
        }
        if linked {
            matched += 1
        }
    }
    Ok(matched)
}

#[derive(Default)]
pub struct Taps {
    processes: Vec<Child>,
    watcher: Option<JoinHandle<()>>,
    pub sources: Vec<String>,
}

impl Taps {
    pub fn open(apps: &[String]) -> Result<Self> {
        let mut taps = Self::default();
        if apps.is_empty() {
            return Ok(taps);
        }
        let mut routes = vec![];
        for (index, app) in apps.iter().enumerate() {
            let id = format!("fastvideo_{}_{index}", std::process::id());
            let target = format!("{id}_in");
            let mut c = Command::new("pw-loopback");
            c.args(["-n",&id,"-l","20","-i",&format!("node.name={target} node.autoconnect=false node.always-process=true stream.dont-remix=true"),
                "-o",&format!("node.name={id} media.class=Audio/Source priority.session=0 node.virtual=true node.always-process=true node.description=FastVideo")]);
            crate::encoder::stop_with_parent(&mut c);
            taps.processes.push(c.spawn().context("pw-loopback")?);
            taps.sources.push(id);
            routes.push((app.clone(), target));
        }
        let mut monitor = Command::new("pw-link");
        monitor.args(["-m", "-o", "-I"]).stdout(Stdio::piped());
        crate::encoder::stop_with_parent(&mut monitor);
        let mut monitor = monitor.spawn().context("pw-link")?;
        let stdout = monitor.stdout.take().unwrap();
        taps.processes.push(monitor);
        let mut connected = false;
        for _ in 0..15 {
            thread::sleep(Duration::from_millis(70));
            if connect(&graph()?, &routes)? == apps.len() {
                connected = true;
                break;
            }
        }
        ensure!(connected, "PipeWire · {}", apps.join(", "));
        // Follow applications that close and recreate their playback streams.
        taps.watcher = Some(thread::spawn(move || {
            let mut stream = BufReader::new(stdout);
            while let Ok(bytes) = stream.fill_buf() {
                if bytes.is_empty() {
                    break;
                }
                let len = bytes.len();
                stream.consume(len);
                thread::sleep(Duration::from_millis(100));
                if let Ok(nodes) = graph() {
                    let _ = connect(&nodes, &routes);
                }
            }
        }));
        Ok(taps)
    }

    pub fn alive(&mut self) -> bool {
        self.processes
            .iter_mut()
            .all(|p| matches!(p.try_wait(), Ok(None)))
    }
}

impl Drop for Taps {
    fn drop(&mut self) {
        for child in self.processes.iter_mut().rev() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(thread) = self.watcher.take() {
            let _ = thread.join();
        }
    }
}
