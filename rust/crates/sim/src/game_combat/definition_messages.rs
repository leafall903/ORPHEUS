//! Ordered delivery to passive StateScript roots bound by rigid definitions.
//! Delivery happens outside the sending VM. An ECS generation, not a wire
//! alone, identifies the recipient between enqueue and dispatch.

use std::{collections::VecDeque, sync::Arc};

use bevy_ecs::{component::Component, entity::Entity, resource::Resource, world::World};

use super::dynamic_definitions::{self as definitions, DynamicDefinition};
use crate::{
    room_script_world::{
        RoomScriptWorld,
        components::{AreaModeRules, RoomPublicationSubject, ScriptEnvResource},
    },
    script_init::{Component as Vm, MAX_INIT_WORK, Root, body_roots},
    script_runtime::FRAME_MS,
    script_wire::{Value, Variables},
    world::GAME_MODE_ENTITY,
};

#[derive(Component)]
struct Receiver {
    wire: u32,
    vm: Vm,
}

struct Delivery {
    actor: Entity,
    wire: u32,
    sender: u32,
    topic: u64,
    parameters: Variables,
}

#[derive(Resource, Default)]
struct Inbox(VecDeque<Pending>);

enum Pending {
    Body(Delivery),
    Mode { graph: u32, message: Delivery },
}

#[derive(Resource)]
struct ModeListener {
    subject: Entity,
    vm: Vm,
}

// Keep the return path on the same bounded FIFO. The sender VM is detached
// during execution, so its variables are readable only after step reinserts it.
pub(crate) fn broadcast_to_mode(
    world: &mut World,
    actor: Entity,
    wire: u32,
    topic: u64,
    parameters: &Variables,
) -> bool {
    if !world.contains_resource::<AreaModeRules>()
        || !definitions::subject_matches(world, wire, actor)
    {
        return false;
    }
    let Some(graph) = world
        .get_resource::<ScriptEnvResource>()
        .and_then(|env| env.graphs.mode_message_graph(env.mode, topic))
    else {
        return false;
    };
    let Some(mut inbox) = world.get_resource_mut::<Inbox>() else {
        return false;
    };
    if inbox.0.len() >= MAX_INIT_WORK {
        return false;
    }
    inbox.0.push_back(Pending::Mode {
        graph,
        message: Delivery {
            actor,
            wire,
            sender: wire,
            topic,
            parameters: parameters.clone(),
        },
    });
    true
}

fn advance_mode(
    world: &mut World,
    now_ms: u64,
    pending: Option<(u32, Delivery)>,
) -> Result<(), String> {
    let mut listener = if let Some(listener) = world.remove_resource::<ModeListener>() {
        listener
    } else {
        let Some((graph, _)) = &pending else {
            return Ok(());
        };
        let env = world.resource::<ScriptEnvResource>();
        let graphs = Arc::clone(&env.graphs);
        let seed = (*env.mode_variables).clone();
        let frame = u32::try_from(now_ms / FRAME_MS).map_err(|_| "mode listener clock overflow")?;
        let subject = world
            .spawn(RoomPublicationSubject {
                wire: GAME_MODE_ENTITY,
                position: None,
            })
            .id();
        let vm = Vm::start(
            graphs,
            GAME_MODE_ENTITY,
            seed,
            vec![Root::new(1, *graph).into_listener()],
            frame,
            &mut RoomScriptWorld::new(world, subject),
            MAX_INIT_WORK,
        )
        .map_err(|e| {
            world.despawn(subject);
            e.to_string()
        })?;
        ModeListener { subject, vm }
    };
    let result = (|| {
        let mut host = RoomScriptWorld::new(world, listener.subject);
        if listener.vm.now_ms() < now_ms {
            listener.vm.advance_clock(now_ms, &mut host)?;
        }
        if let Some((_, message)) = pending {
            listener.vm.queue_entity_message_from(
                message.sender,
                message.topic,
                message.parameters,
            )?;
            listener.vm.run_now(&mut host)?;
        }
        Ok::<_, crate::script_init::InitFault>(())
    })();
    world.insert_resource(listener);
    result.map_err(|e| e.to_string())
}

pub(crate) fn enqueue(
    world: &mut World,
    sender: u32,
    wire: u32,
    topic: u64,
    parameters: &Variables,
) -> bool {
    let Some(actor) = definitions::subject(world, wire) else {
        return false;
    };
    let Some(body) = world.get::<DynamicDefinition>(actor) else {
        return false;
    };
    if !body.graphs.accepts_body_message(body.definition, topic) {
        return false;
    }
    world.init_resource::<Inbox>();
    let mut inbox = world.resource_mut::<Inbox>();
    if inbox.0.len() >= MAX_INIT_WORK {
        return false;
    }
    inbox.0.push_back(Pending::Body(Delivery {
        actor,
        wire,
        sender,
        topic,
        parameters: parameters.clone(),
    }));
    true
}

pub(crate) fn variable(world: &World, wire: u32, id: u32) -> Option<Value> {
    let actor = definitions::subject(world, wire)?;
    let snapshot = world.get::<Receiver>(actor)?.vm.snapshot()?;
    snapshot
        .resolved_bindings
        .get(&(0, id))
        .or_else(|| snapshot.variables.get(&id))
        .cloned()
}

fn attach(world: &mut World, actor: Entity, wire: u32, now_ms: u64) -> Result<Receiver, String> {
    let body = world
        .get::<DynamicDefinition>(actor)
        .ok_or("missing rigid subject")?;
    let graphs = Arc::clone(&body.graphs);
    let record = graphs
        .entity_body(body.definition)
        .ok_or("missing rigid binding")?;
    let roots = body_roots(record)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(Root::into_listener)
        .collect();
    let frame = u32::try_from(now_ms / FRAME_MS).map_err(|_| "rigid listener clock overflow")?;
    let vm = Vm::start(
        graphs,
        wire,
        Variables::new(),
        roots,
        frame,
        &mut RoomScriptWorld::new(world, actor),
        MAX_INIT_WORK,
    )
    .map_err(|error| error.to_string())?;
    Ok(Receiver { wire, vm })
}

fn step(
    world: &mut World,
    actor: Entity,
    wire: u32,
    now_ms: u64,
    message: Option<Delivery>,
) -> Result<(), String> {
    if !definitions::subject_matches(world, wire, actor) {
        return Ok(());
    }
    let mut receiver = match world.entity_mut(actor).take::<Receiver>() {
        Some(receiver) => receiver,
        None => attach(world, actor, wire, now_ms)?,
    };
    let result = (|| {
        let vm = &mut receiver.vm;
        if vm.now_ms() < now_ms {
            vm.advance_clock(now_ms, &mut RoomScriptWorld::new(world, actor))?;
        }
        if let Some(message) = message {
            if definitions::subject_matches(world, wire, actor) {
                vm.queue_entity_message_from(message.sender, message.topic, message.parameters)?;
                vm.run_now(&mut RoomScriptWorld::new(world, actor))?;
            }
        }
        Ok::<_, crate::script_init::InitFault>(())
    })();
    // An authored action can retire the receiver while it is being advanced.
    if definitions::subject_matches(world, wire, actor) {
        world.entity_mut(actor).insert(receiver);
    }
    result.map_err(|error| error.to_string())
}

pub(crate) fn advance(world: &mut World, now_ms: u64) -> Result<(), String> {
    if !world.contains_resource::<Inbox>() {
        return Ok(());
    }
    advance_mode(world, now_ms, None)?;
    let mut active: Vec<_> = world
        .query::<(Entity, &Receiver)>()
        .iter(world)
        .map(|(actor, receiver)| (receiver.wire, actor))
        .collect();
    active.sort_unstable_by_key(|&(wire, _)| wire);
    for (wire, actor) in active {
        step(world, actor, wire, now_ms, None)?;
    }
    for _ in 0..MAX_INIT_WORK {
        let Some(message) = world.resource_mut::<Inbox>().0.pop_front() else {
            return Ok(());
        };
        match message {
            Pending::Body(message) => {
                step(world, message.actor, message.wire, now_ms, Some(message))?
            }
            Pending::Mode { graph, message } => {
                if definitions::subject_matches(world, message.wire, message.actor) {
                    advance_mode(world, now_ms, Some((graph, message)))?;
                }
            }
        }
    }
    if world.resource::<Inbox>().0.is_empty() {
        Ok(())
    } else {
        Err("rigid message dispatch exceeded the room work budget".into())
    }
}

#[cfg(test)]
mod tests;
