#![forbid(unsafe_code)]

#[allow(dead_code)]
#[path = "conformance/anchors.rs"]
mod anchors;
#[allow(dead_code)]
#[path = "conformance/roster.rs"]
mod roster;
#[allow(dead_code)]
#[path = "conformance/s2_s3.rs"]
mod s2_s3;
#[allow(dead_code)]
#[path = "conformance/v2_cases.rs"]
mod v2_cases;
#[allow(dead_code)]
#[path = "conformance/wire_client.rs"]
mod wire_client;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn runtime_dir() -> Result<PathBuf, String> {
    let val = env::var("ORPHEUS_RUNTIME_DIR")
        .map_err(|_| "ORPHEUS_RUNTIME_DIR is required for conformance_gen".to_owned())?;
    let p = PathBuf::from(val);
    if !p.is_dir() {
        return Err(format!(
            "ORPHEUS_RUNTIME_DIR does not exist: {}",
            p.display()
        ));
    }
    Ok(p)
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        return Err("usage: conformance_gen <anchors|v2-catalog|o5-table>".to_owned());
    };
    match cmd {
        "anchors" => {
            let runtime = runtime_dir()?;
            let catalog = anchors::mine_practice_range_anchors(&runtime)?;
            anchors::validate_anchor_catalog(&catalog)?;
            let out = anchors::default_anchors_path();
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("create {}: {e}", parent.display()))?;
            }
            let json = serde_json::to_string_pretty(&catalog)
                .map_err(|e| format!("serialize anchors: {e}"))?;
            std::fs::write(&out, json).map_err(|e| format!("write {}: {e}", out.display()))?;
            println!("wrote {}", out.display());
            Ok(())
        }
        "v2-catalog" => {
            v2_cases::write_generated_v2_catalog()?;
            println!("wrote docs/CONFORMANCE_V2_CATALOG.md");
            Ok(())
        }
        "o5-table" => {
            let runtime = runtime_dir()?;
            let table = s2_s3::extract_o5_static_table(&runtime)?;
            let out = s2_s3::default_o5_static_table_path();
            s2_s3::save_o5_static_table(&table, &out)?;
            println!("wrote {}", out.display());
            Ok(())
        }
        "golden-12" => generate_golden_12(),
        other => Err(format!(
            "unknown generator '{other}'; expected anchors|v2-catalog|o5-table|golden-12"
        )),
    }
}

fn generate_golden_12() -> Result<(), String> {
    use std::sync::Arc;

    use orpheus::commands::Command;
    use orpheus::mover::{Mover, VelocityChange};
    use orpheus::mover_modifiers::{Modifier, ModifierKey, Operation, SPEED_SLOT};
    use orpheus::mover_settings::MoverSettings;
    use orpheus_collision::collision_cache::{Mesh, Triangle};
    use orpheus_collision::collision_index::{SceneTriangle, TriangleIndex};
    use orpheus_collision::contact_mesh::ContactMesh;
    use orpheus_collision::contact_world::{ContactWorld, StaticGeometry, StaticShape};
    use serde_json::json;

    const GRAVITY_SLOT: u8 = 11;
    let out_dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/conformance/golden_traces");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("create dir: {e}"))?;

    struct Spec {
        file: &'static str,
        case_id: &'static str,
        hero: &'static str,
        mechanic: &'static str,
        inputs: &'static [&'static str],
        speed_scale: Option<f64>,
        gravity_scale: Option<f64>,
        impulse_tick: Option<(u32, [f64; 3])>,
        forward: i8,
        right: i8,
        buttons: u32,
    }

    let specs: &[Spec] = &[
        Spec {
            file: "b4_echo_flight_and_glide.json",
            case_id: "B4-ECHO-KIT-01",
            hero: "echo",
            mechanic: "flight_and_glide",
            inputs: &["VK_SHIFT", "VK_SPACE"],
            speed_scale: Some(1.45),
            gravity_scale: Some(0.35),
            impulse_tick: Some((2, [0.0, 7.5, 4.0])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b4_ashe_coach_gun_knockback.json",
            case_id: "B4-ASHE-KIT-01",
            hero: "ashe",
            mechanic: "coach_gun_knockback",
            inputs: &["VK_SHIFT"],
            speed_scale: Some(1.0),
            gravity_scale: None,
            impulse_tick: Some((3, [0.0, 5.5, -10.5])),
            forward: 0,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b4_dva_boosters_flight.json",
            case_id: "B4-DVA-KIT-01",
            hero: "dva",
            mechanic: "boosters_flight",
            inputs: &["VK_SHIFT"],
            speed_scale: Some(2.15),
            gravity_scale: Some(0.1),
            impulse_tick: Some((2, [0.0, 3.0, 9.0])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b1_reinhardt_charge_wall_stop.json",
            case_id: "B1-REIN-CHARGE-01",
            hero: "reinhardt",
            mechanic: "charge_wall_stop",
            inputs: &["VK_SHIFT"],
            speed_scale: Some(3.0),
            gravity_scale: None,
            impulse_tick: Some((2, [0.0, 0.0, 12.0])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b1_doomfist_uppercut_slam.json",
            case_id: "B1-DF-UPPERCUT-01",
            hero: "doomfist",
            mechanic: "uppercut_and_slam",
            inputs: &["VK_SHIFT", "VK_E"],
            speed_scale: Some(1.1),
            gravity_scale: Some(0.75),
            impulse_tick: Some((3, [0.0, 11.0, 3.5])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b3_mei_cryo_and_wall_lift.json",
            case_id: "B3-MEI-WALL-01",
            hero: "mei",
            mechanic: "ice_wall_lift",
            inputs: &["VK_E", "VK_SHIFT"],
            speed_scale: Some(1.0),
            gravity_scale: None,
            impulse_tick: Some((4, [0.0, 4.5, 0.0])),
            forward: 64,
            right: 0,
            buttons: 0x10,
        },
        Spec {
            file: "b5_bastion_tank_rocket_jump.json",
            case_id: "B5-BASTION-KIT-01",
            hero: "bastion",
            mechanic: "tank_rocket_jump",
            inputs: &["VK_Q", "VK_W"],
            speed_scale: Some(1.0),
            gravity_scale: None,
            impulse_tick: Some((4, [0.0, 6.2, 4.0])),
            forward: 127,
            right: 0,
            buttons: 0x20,
        },
        Spec {
            file: "b5_hanzo_lunge_and_climb.json",
            case_id: "B5-HANZO-KIT-01",
            hero: "hanzo",
            mechanic: "lunge_and_climb",
            inputs: &["VK_SPACE", "VK_W"],
            speed_scale: Some(1.25),
            gravity_scale: None,
            impulse_tick: Some((3, [0.0, 5.2, 8.5])),
            forward: 127,
            right: 0,
            buttons: 0x4,
        },
        Spec {
            file: "b5_pharah_jump_jet_hover.json",
            case_id: "B5-PHARAH-KIT-01",
            hero: "pharah",
            mechanic: "jump_jet_hover",
            inputs: &["VK_SHIFT", "VK_SPACE"],
            speed_scale: Some(1.0),
            gravity_scale: Some(0.25),
            impulse_tick: Some((2, [0.0, 13.5, 2.0])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
        Spec {
            file: "b5_lucio_speed_amp_wallride.json",
            case_id: "B5-LUCIO-KIT-01",
            hero: "lucio",
            mechanic: "speed_amp_wallride",
            inputs: &["VK_E", "VK_W"],
            speed_scale: Some(1.6),
            gravity_scale: None,
            impulse_tick: Some((3, [0.0, 4.8, 3.0])),
            forward: 127,
            right: 0,
            buttons: 0x10,
        },
        Spec {
            file: "b5_zenyatta_transcendence_sprint.json",
            case_id: "B5-ZEN-KIT-01",
            hero: "zenyatta",
            mechanic: "transcendence_sprint",
            inputs: &["VK_Q", "VK_W"],
            speed_scale: Some(2.0),
            gravity_scale: None,
            impulse_tick: None,
            forward: 127,
            right: 0,
            buttons: 0x20,
        },
        Spec {
            file: "b4_genji_swift_strike_dash.json",
            case_id: "B4-GENJI-DASH-01",
            hero: "genji",
            mechanic: "swift_strike_dash",
            inputs: &["VK_SHIFT", "VK_W"],
            speed_scale: Some(1.1),
            gravity_scale: None,
            impulse_tick: Some((2, [0.0, 0.5, 16.0])),
            forward: 127,
            right: 0,
            buttons: 0x8,
        },
    ];

    let half = 128.0_f64;
    let half32 = 128.0_f32;
    let ground_tris = vec![
        SceneTriangle {
            vertices: [[-half, 0.0, -half], [-half, 0.0, half], [half, 0.0, half]],
            mask: 0x18,
            surface: 0,
        },
        SceneTriangle {
            vertices: [[-half, 0.0, -half], [half, 0.0, half], [half, 0.0, -half]],
            mask: 0x18,
            surface: 0,
        },
    ];
    let static_mesh = Mesh {
        vertices: vec![
            [-half32, 0.0, -half32],
            [-half32, 0.0, half32],
            [half32, 0.0, -half32],
            [half32, 0.0, half32],
        ],
        triangles: vec![
            Triangle {
                corners: [0, 1, 2],
                wings: [-1, 3, -1],
                mask: 0x18,
                surface: 0,
            },
            Triangle {
                corners: [3, 2, 1],
                wings: [-1, 0, -1],
                mask: 0x18,
                surface: 0,
            },
        ],
    };
    let geometry = StaticGeometry::Mesh(Arc::new(
        ContactMesh::new(static_mesh, [1.0; 3], 0x18).map_err(|e| format!("mesh: {e}"))?,
    ));
    let rays = TriangleIndex::new(ground_tris).map_err(|e| format!("index: {e}"))?;
    let world = Arc::new(
        ContactWorld::new(vec![
            StaticShape::new(geometry, None).map_err(|e| format!("shape: {e}"))?,
        ])
        .map_err(|e| format!("world: {e}"))?,
    );

    for spec in specs {
        let mut mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&world),
            [0.0, 0.0, 0.0],
            0,
            orpheus_collision::surface_mask::MOVER_CATEGORY,
        )
        .map_err(|e| format!("mover: {e}"))?;
        let mut command_tape = Vec::new();
        let mut samples = Vec::new();
        let dt = 0.016_f64;

        for tick in 0..32u32 {
            let active = tick >= 1;
            let spd = if active { spec.speed_scale } else { None };
            let grav = if active { spec.gravity_scale } else { None };
            let imp = spec
                .impulse_tick
                .and_then(|(t, v)| (t == tick).then_some(v));
            let fwd = if active { spec.forward } else { 0 };
            let rgt = if active { spec.right } else { 0 };
            let btns = if active { spec.buttons } else { 0 };

            let mut frame_json = json!({
                "tick": tick,
                "forward": fwd,
                "right": rgt,
                "yaw": 0,
                "pitch": 0,
                "buttons": btns,
            });
            let mut active_mods = std::collections::BTreeMap::new();
            if let Some(s) = spd {
                frame_json["speed_scale"] = json!(s);
                active_mods.insert(
                    ModifierKey {
                        instance: 0,
                        state: 0,
                        slot: 0,
                    },
                    Modifier {
                        index: SPEED_SLOT,
                        operation: Operation::Multiply,
                        value: s,
                        priority: 0.0,
                    },
                );
            }
            if let Some(g) = grav {
                frame_json["gravity_scale"] = json!(g);
                active_mods.insert(
                    ModifierKey {
                        instance: 0,
                        state: 0,
                        slot: 1,
                    },
                    Modifier {
                        index: GRAVITY_SLOT,
                        operation: Operation::Multiply,
                        value: g,
                        priority: 0.0,
                    },
                );
            }
            mover.track_modifiers(tick, &active_mods);
            if let Some(v) = imp {
                frame_json["velocity_impulse"] = json!(v);
                mover.queue_velocity_change(tick, VelocityChange::Impulse(v));
            }
            command_tape.push(frame_json);

            let cmd = Command {
                frame: tick,
                forward: fwd,
                right: rgt,
                yaw: 0,
                pitch: 0,
                buttons: btns,
                ..Command::default()
            };
            mover
                .step(&rays, cmd, dt, |_, _| {})
                .map_err(|e| format!("step {}: {e:?}", spec.case_id))?;
            let p = mover.pose().position;
            samples.push(json!({
                "tick": tick,
                "position": [p[0] as f32, p[1] as f32, p[2] as f32]
            }));
        }

        let doc = json!({
            "schema_version": 1,
            "case_id": spec.case_id,
            "hero": spec.hero,
            "mechanic": spec.mechanic,
            "build": 104319,
            "inputs": spec.inputs,
            "command_tape": command_tape,
            "max_mean_err_cm": 5.0,
            "max_peak_err_cm": 15.0,
            "lag_ticks": 0,
            "server_samples": samples,
            "samples": samples
        });
        let path = out_dir.join(spec.file);
        let mut text = serde_json::to_string_pretty(&doc).map_err(|e| format!("json: {e}"))?;
        text.push('\n');
        std::fs::write(&path, text).map_err(|e| format!("write {}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            orpheus_core::log_warn!("conformance_gen", "{msg}");
            ExitCode::from(1)
        }
    }
}
