//! Execute the placement's immediate reset assignments on the first assembly edge.
use super::*;
use crate::{
    room_primitives::{BarrierKind, RouteGateCommand},
    script_expr::{self, EmptyContext},
    script_graph::GraphStore,
};
use std::time::Duration;

struct Reset {
    root: Root,
    moving: Variable,
    request: Variable,
    settled: Variable,
}

fn bind(graph: &Graph, topic: u64) -> Option<Reset> {
    let mut entries = graph
        .entries
        .iter()
        .flatten()
        .filter_map(|&pos| graph.node(pos))
        .filter(|node| {
            node.runs_on_server()
                && node.class == "STUStatescriptEntryGameMessage"
                && node.literal_game_message_id() == Some(topic)
        });
    let entry = entries.next().filter(|_| entries.next().is_none())?;
    let mut current = entry;
    let mut scope = BTreeSet::from([entry.pos]);
    let mut outputs = Vec::new();
    while let Some(next) = actions(graph, current, "m_outPlug").next() {
        if next.class != "STUStatescriptActionSetVar"
            || !scope.insert(next.pos)
            || actions(graph, current, "m_outPlug").nth(1).is_some()
        {
            return None;
        }
        outputs.push((
            lvalue(next.field("m_out_Var")?).ok()??,
            next.field("m_value")?,
        ));
        current = next;
    }
    let [(moving, clear), (request, source), (settled, target)] = outputs.as_slice() else {
        return None;
    };
    let initial = dynamic(source).ok()??;
    if [moving, request, settled, &initial]
        .iter()
        .any(|v| v.scope != Scope::Instance)
        || dynamic(target).ok()?? != *request
        || script_expr::evaluate(clear, &mut EmptyContext).ok()? != Value::Bool(false)
    {
        return None;
    }
    let mut root = Root::scoped(ROOT, graph.index, Arc::new(scope));
    // Unspecified placement booleans begin cleared.
    root.variables.insert(initial.id, Value::Bool(false));
    Some(Reset {
        root,
        moving: *moving,
        request: *request,
        settled: *settled,
    })
}

pub(super) fn deliver(
    scene: &mut PreparedScene,
    message: &RoomMessage,
    at: Duration,
) -> io::Result<()> {
    let Some(scripts) = scene
        .map
        .payload_route
        .as_ref()
        .map(|route| &route.barrier_scripts)
        .or_else(|| {
            scene
                .map
                .capture_course
                .as_ref()
                .map(|course| &course.barrier_scripts)
        })
    else {
        return Ok(());
    };
    let Some(mode) = &scene.custom_mode else {
        return Ok(());
    };
    let Some(round) = scene.simulation.pvp_objective_mut() else {
        return Ok(());
    };
    let barriers = round.room_barriers_mut();
    let mut pending = Vec::new();
    for entry in &barriers.entries {
        if entry.kind != BarrierKind::Door || entry.payload_unlock || entry.gate_tag.is_some() {
            continue;
        }
        let Some([binding]) = scripts.get(&entry.placeable).map(Vec::as_slice) else {
            continue;
        };
        let Some(mut reset) = mode
            .graphs
            .graph(binding.graph)
            .and_then(|graph| bind(graph, message.id))
        else {
            continue;
        };
        for (&id, operand) in &binding.variables {
            if let Some(value) = reset.root.variables.get_mut(&id) {
                *value =
                    script_expr::evaluate(operand, &mut EmptyContext).map_err(io::Error::other)?;
            }
        }
        let current = barriers.gate_commands.get(&entry.entity);
        if let Some(command) = current {
            reset
                .root
                .variables
                .insert(reset.request.id, Value::Bool(command.opened));
            reset.root.variables.insert(
                reset.moving.id,
                Value::Bool(command.ends_at > at.as_secs_f64()),
            );
        }
        pending.push((entry.entity, entry.position, reset, current.is_some()));
    }
    let mut changes = Vec::new();
    for (wire, position, reset, had_command) in pending {
        let ecs = &mut scene.simulation.world;
        let subject = ecs
            .spawn(RoomPublicationSubject {
                wire,
                position: Some(position),
            })
            .id();
        let result = run(
            &mode.graphs,
            wire,
            reset,
            message,
            &mut RoomScriptWorld::new(ecs, subject),
        );
        ecs.despawn(subject);
        let opened = result?;
        if had_command || opened {
            let now = at.as_secs_f64();
            changes.push((
                wire,
                RouteGateCommand {
                    opened,
                    starts_at: now,
                    ends_at: now,
                    collision_at: now,
                },
            ));
        }
    }
    if let Some(round) = scene.simulation.pvp_objective_mut() {
        round.room_barriers_mut().gate_commands.extend(changes);
    }
    Ok(())
}

fn run(
    graphs: &Arc<GraphStore>,
    wire: u32,
    reset: Reset,
    message: &RoomMessage,
    host: &mut RoomScriptWorld<'_>,
) -> io::Result<bool> {
    let mut vm = Component::start_with_public_schema(
        Arc::clone(graphs),
        wire,
        Variables::new(),
        vec![reset.root],
        0,
        host,
        MAX_INIT_WORK,
    )
    .map_err(io::Error::other)?;
    if vm
        .queue_placement_message_from(GAME_MODE_ENTITY, message.clone())
        .map_err(io::Error::other)?
        != 1
    {
        return Err(io::Error::other(
            "assembly reset must have one door receiver",
        ));
    }
    vm.advance_frame(1, host).map_err(io::Error::other)?;
    check(&vm)?;
    match (
        vm.resolved_variable(ROOT, reset.moving),
        vm.resolved_variable(ROOT, reset.request),
        vm.resolved_variable(ROOT, reset.settled),
    ) {
        (Some(Value::Bool(false)), Some(Value::Bool(open)), Some(Value::Bool(settled)))
            if open == settled =>
        {
            Ok(open)
        }
        _ => Err(io::Error::other("assembly door did not settle")),
    }
}
