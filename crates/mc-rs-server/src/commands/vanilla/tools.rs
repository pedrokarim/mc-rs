//! Dedicated-server commands and the empty GameTest registry.
use super::{CommandCx, Env, ParsedCommand};

fn report(cx: &mut CommandCx, result: Result<String, String>) {
    match result {
        Ok(message) => {
            cx.out.success(message, vec![]);
            cx.out.count(1);
        }
        Err(error) => cx.out.error(error, vec![]),
    }
}

pub fn limits(_: &mut Env, cx: &mut CommandCx, _: &ParsedCommand) {
    report(
        cx,
        crate::connection::packet_limits::reload()
            .map(|()| "Packet limit config updated".to_owned()),
    );
}

// shortcut: no GameTest scripting module or structure editor, revisit when behavior packs register tests.
// shortcut: full voxel hits only, refine with GameTest selection shapes for non-solid blocks.
fn targeted_block(env: &Env, cx: &CommandCx) -> Option<[i32; 3]> {
    cx.origin.executor?;
    let mut eye = cx.origin.position;
    eye[1] += crate::commands::context::PLAYER_EYE_HEIGHT;
    let dir = mc_rs_command::coords::local_to_world([0.0; 3], cx.origin.rotation, [0.0, 0.0, 1.0]);
    let mut cell = eye.map(|v| v.floor() as i32);
    let stride = dir.map(|d| {
        if d.abs() < 1e-12 {
            0
        } else {
            d.signum() as i32
        }
    });
    let mut next: [f64; 3] = std::array::from_fn(|i| {
        if stride[i] == 0 {
            return f64::INFINITY;
        }
        (f64::from(cell[i]) + f64::from(stride[i].max(0)) - eye[i]) / dir[i]
    });
    loop {
        let [x, y, z] = cell;
        if !super::blocks::in_world(cell) || !env.rt.is_chunk_loaded(x, z) {
            return None;
        }
        if env.rt.world_block_at(x, y, z) != crate::world::block_registry::BLOCKS.air {
            return Some(cell);
        }
        let distance = next.into_iter().fold(f64::INFINITY, f64::min);
        if distance > 6.0 {
            return None;
        }
        for i in 0..3 {
            if next[i] <= distance + 1e-10 {
                cell[i] += stride[i];
                next[i] += dir[i].abs().recip();
            }
        }
    }
}

pub fn game_test(env: &mut Env, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let mode = parsed.enum_value("mode").unwrap_or_default();
    let (key, params) = match mode {
        "runthis" | "runthese" => (
            "missingStructure",
            vec![if mode == "runthis" { "15" } else { "200" }],
        ),
        "run" => (
            "testMissing",
            vec![parsed.text("testName").unwrap_or_default()],
        ),
        "runset" => ("noTestsFound", vec![""]),
        "runsetuntilfail" => ("noTestsFound", vec![parsed.text("tag").unwrap_or_default()]),
        "pos" => {
            if let Some(pos) = targeted_block(env, cx) {
                cx.out.error(
                    "gameTest.error.cannotFindStuctureBlockContainingBlock",
                    pos.map(|v| v.to_string()).to_vec(),
                );
                return;
            }
            ("cannotFindLookedAtBlock", vec![])
        }
        "clearall" | "stopall" => return,
        _ => {
            cx.out.error("commands.generic.notimplemented", vec![]);
            return;
        }
    };
    cx.out.error(
        format!("gameTest.error.{key}"),
        params.into_iter().map(str::to_owned).collect(),
    );
}

// shortcut: the server retains the editor list separately, enforce it when editor sessions are supported.
pub fn editor_allowlist(env: &mut Env, cx: &mut CommandCx, _: &ParsedCommand) {
    let result = load_editor(std::path::Path::new("editor_allowlist.json")).map(|list| {
        env.rt.command_state().editor_allowlist = list;
        "editor-allowlist reloaded from file".to_owned()
    });
    report(cx, result);
}

fn load_editor(path: &std::path::Path) -> Result<Vec<serde_json::Value>, String> {
    let data = match std::fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.to_string()),
    };
    serde_json::from_slice(&data).map_err(|e| e.to_string())
}

pub fn identity(env: &mut Env, cx: &mut CommandCx, p: &ParsedCommand) {
    if cx.depth != 0
        || !matches!(
            cx.origin.kind,
            crate::commands::context::OriginKind::Console
        )
    {
        cx.out.error("commands.generic.permission", vec![]);
        return;
    }
    let Some(key) = env.rt.command_state().saved_identity.as_ref() else {
        cx.out.error("NetherNet is disabled.", vec![]);
        return;
    };
    let action = p.enum_value("action").unwrap_or_default();
    let result = (|| -> std::io::Result<String> {
        if action == "save" {
            key.save()?;
            return Ok("Saved server identity key.".into());
        }
        if !key.exists()? {
            return Ok("No saved server identity key exists.".into());
        }
        if action == "delete" {
            key.delete()?;
            return Ok(
                "Deleted server identity key. Restart the server to use a new identity key.".into(),
            );
        }
        Ok("A saved server identity key exists.".into())
    })();
    report(cx, result.map_err(|e| e.to_string()));
}

#[derive(Debug, Clone)]
pub(crate) struct Capture {
    start: std::time::Instant,
    events: u64,
    bytes: u64,
}
impl Capture {
    pub(super) fn event(&mut self, bytes: usize) {
        self.events += 1;
        self.bytes += bytes as u64;
    }

    fn finish(&self, mode: &str) -> std::io::Result<String> {
        use std::io::Write;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let data = serde_json::json!({"duration_ms":self.start.elapsed().as_millis(),"script_events":self.events,
            "message_bytes":self.bytes,"server_timings":crate::timings::get().report()});
        let path = format!("logs/script-{mode}-{stamp}.json");
        std::fs::create_dir_all("logs")?;
        let mut file = std::fs::File::create_new(&path)?;
        file.write_all(data.to_string().as_bytes())?;
        Ok(path)
    }
}

// shortcut: native script events only, add debugger transport and JS stacks with the script VM.
pub fn script(env: &mut Env, cx: &mut CommandCx, p: &ParsedCommand) {
    let mode = p.enum_value("mode").unwrap_or_default();
    let action = p.enum_value("action").unwrap_or_default();
    if mode == "debugger" {
        if action == "close" {
            report(cx, Ok("Debugger closed".into()));
        } else {
            cx.out.error("No script debugger is available.", vec![]);
        }
        return;
    }
    let state = env.rt.command_state();
    let (slot, title) = if mode == "profiler" {
        (&mut state.profiler, "Profiler")
    } else {
        (&mut state.diagnostics, "Diagnostics capture")
    };
    if matches!(action, "start" | "startcapture") {
        slot.get_or_insert_with(|| Capture {
            start: std::time::Instant::now(),
            events: 0,
            bytes: 0,
        });
        report(cx, Ok(format!("{title} started")));
    } else if let Some(capture) = slot {
        match capture.finish(mode) {
            Ok(path) => {
                *slot = None;
                report(cx, Ok(format!("{title} stopped - saved to '{path}'")));
            }
            Err(e) => report(cx, Err(e.to_string())),
        }
    } else {
        report(
            cx,
            Err(if mode == "profiler" {
                "Profiler stopped. Failed to save profile."
            } else {
                "Failed to capture diagnostics."
            }
            .to_owned()),
        );
    }
}
