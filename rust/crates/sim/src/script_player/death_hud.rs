use super::lifecycle::PlayerBodyRuntime;
use crate::{room_script_world::RoomScriptWorld, script_wire::Value};

/// Write native death HUD entity variables (`478 = true`, `6034 = 0.25s quantized remaining`,
/// `6036 = normalized ratio`) only when `478` or the quantized seconds change.
pub(crate) fn sync_death_hud(
    runtime: &mut PlayerBodyRuntime,
    remaining_secs: f64,
    total_secs: f64,
) -> bool {
    let denom = total_secs.max(0.25);
    let quantized = ((remaining_secs * 4.0).ceil() / 4.0).clamp(0.0, denom);
    let ratio = (quantized / denom).clamp(0.0, 1.0);
    let snapshot = runtime.component.snapshot();
    let same_dead = snapshot.and_then(|s| s.variables.get(&478)) == Some(&Value::Bool(true));
    let same_secs = snapshot
        .and_then(|s| s.variables.get(&6034))
        .is_some_and(|v| matches!(v, Value::Float(f) if (*f - quantized).abs() < 1e-6));
    if same_dead && same_secs {
        return false;
    }
    let mut world = RoomScriptWorld::new(&mut runtime.ecs, runtime.subject);
    if let Err(err) = runtime
        .component
        .set_entity_variable(478, Value::Bool(true), &mut world)
    {
        runtime.diagnostics.push(format!("death hud 478: {err}"));
    }
    if let Err(err) =
        runtime
            .component
            .set_entity_variable(6034, Value::Float(quantized), &mut world)
    {
        runtime.diagnostics.push(format!("death hud 6034: {err}"));
    }
    if let Err(err) = runtime
        .component
        .set_entity_variable(6036, Value::Float(ratio), &mut world)
    {
        runtime.diagnostics.push(format!("death hud 6036: {err}"));
    }
    true
}
